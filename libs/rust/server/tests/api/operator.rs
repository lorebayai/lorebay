use std::env;
use std::ffi::OsStr;
use std::fs;
use std::future::Future;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::Router;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use chrono::{DateTime, Duration as ChronoDuration, FixedOffset, Utc};
use futures_util::FutureExt as _;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AuthState, FinishExportInput, NewAccount, NewOrg, OrgPersonJoin, OrgRole,
    RecordExportInput, StartCloseInput, VerifiedCaller, account_purge_functions, add_org_person,
    cancel_waiting_operator_acts_in, create_org, delete_org_tenant, finish_export,
    list_operator_acts, operator_act_actors_in, read_account_export_in, record_export,
    start_account_close,
};
use lorebay_core::{
    ActorChannel, Allowance, AuditLog, Caller, Entitlements, EntitlementsCapabilities, EventLog,
    EventWake, FreedBytes, Limit, LimitSubject, Preview, Refusal, RefusalKind, StorageOrigin,
    StoreAsk, TenantDetails, TenantSlug, Unlimited, WriteAsk, WriteOperation,
};
use lorebay_database::{Database, DatabaseOptions, begin_read};
use lorebay_http::{ListenerKind, TargetNamespace};
use lorebay_jobs::ProcessRole;
use lorebay_notifications::{InboxQuery, list_deliveries, list_inbox};
use lorebay_server::{
    AccountAction, ActAction, OperatorHooks, Server, ServerCommand, ServerConfig,
};
use lorebay_storage::{
    BlobStoreKind, Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, S3Config,
    Scope, ScopeKind, Settings as StorageSettings, default_blob_store, erase, journal_entry,
};
use lorebay_testkit::MailStub;
use lorebay_testkit::object_store::{LockMode, object_store};
use lorebay_types::{Clock, Secret};
use reqwest::Client;
use sea_orm::sea_query::{
    Alias, Expr, ExprTrait, InsertStatement, LockType, Query, UpdateStatement,
};
use sea_orm::{
    ConnectionTrait, DatabaseExecutor, DatabaseTransaction, DbBackend, DbErr, Value as SeaValue,
};
use serde_json::{Map, Value, json};
use tokio::net::TcpListener;
use tokio::process::Command as AsyncCommand;
use tokio::task::yield_now;
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

use crate::auth_boundary::hold_row;
use crate::helpers::reference_host::ensure_example_built;
use crate::helpers::{
    Fixture, browser_session, json_call, users_file_builder, verbatim,
    wait_for_database_lock_waiters, write_users_file,
};
use crate::listeners::configure;
use crate::notifications::{col, configure_security_email, give_address, qeq, serve_auth};

const REASON: &str = "data request ticket 42";
const CLI_HASH: &str = "cli-refresh-hash-must-not-export";
const AGENT_HASH: &str = "agent-refresh-hash-must-not-export";
const SESSION_HASH: &str = "session-refresh-hash-must-not-export";

mod message;

#[tokio::test]
async fn operator_export_refuses_invalid_proofs_ineligible_and_held_database() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg.clone())).await?;
    let _alice = browser_session(internal, "alice").await;
    let account = account_id(&auth, "alice").await?;
    let out = fixture.directory.path().join("export.json");

    // Unverified account is refused with valid arguments before verifying the address.
    let valid = export_cmd(&account.to_string(), &out, "ops", REASON, &["m", "c"]);
    assert!(run_cmd(cfg.clone(), valid).await.is_err());
    assert!(!out.exists());

    give_address(&auth, "alice").await?;
    assert_bad_args_refused(&cfg, account, &out).await?;
    assert_ineligible_and_held_refused(&cfg, &auth, account, &out).await?;
    assert_eq!(act_count(&auth.database).await?, 0);

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn assert_bad_args_refused(cfg: &ServerConfig, account: Uuid, out: &Path) -> Result<()> {
    for (by, reason, proofs) in [
        ("ops", REASON, vec![]),
        ("ops", REASON, vec!["mailbox"]),
        ("ops", REASON, vec!["same", "same"]),
        ("   ", REASON, vec!["mailbox", "call"]),
        ("ops", "  ", vec!["mailbox", "call"]),
    ] {
        let cmd = export_cmd(&account.to_string(), out, by, reason, &proofs);
        assert!(run_cmd(cfg.clone(), cmd).await.is_err());
        assert!(!out.exists());
    }
    assert!(run_cmd(cfg.clone(), list_cmd(" ", REASON)).await.is_err());
    Ok(())
}

async fn assert_ineligible_and_held_refused(
    cfg: &ServerConfig,
    auth: &AuthState,
    account: Uuid,
    out: &Path,
) -> Result<()> {
    let cmd = export_cmd(&account.to_string(), out, "ops", REASON, &["m", "c"]);
    let stopped = Some(Utc::now().fixed_offset());
    set_stopped_at(&auth.database, account, stopped).await?;
    assert!(run_cmd(cfg.clone(), cmd.clone()).await.is_err());
    assert!(!out.exists());

    set_stopped_at(&auth.database, account, None).await?;
    let hold = ServerCommand::try_parse_from(["lorebayd", "restore", "hold"])?;
    run_cmd(cfg.clone(), hold).await?;
    assert!(run_cmd(cfg.clone(), cmd).await.is_err());
    assert!(run_cmd(cfg.clone(), list_cmd("ops", REASON)).await.is_err());
    assert!(!out.exists());
    Ok(())
}

async fn set_stopped_at(
    db: &Database,
    account: Uuid,
    stopped: Option<DateTime<FixedOffset>>,
) -> Result<()> {
    let stmt = Query::update()
        .table(Alias::new("account"))
        .value(
            Alias::new("stopped_at"),
            SeaValue::ChronoDateTimeWithTimeZone(stopped),
        )
        .and_where(Expr::col(Alias::new("id")).eq(account))
        .to_owned();
    exec_update(db, stmt).await
}

#[tokio::test]
async fn operator_export_writes_allowlisted_file_records_act_and_sends_one_notice() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    configure_security_email(&mut cfg, &stub)?;

    let (serving, internal, auth) = serve_auth(users_file_builder(cfg.clone())).await?;
    let cookie = browser_session(internal, "alice").await;
    let account = give_address(&auth, "alice").await?;
    let org = Uuid::parse_str(auth.org_tenant.get().context("missing org")?)?;
    let person = org_person_id(&auth, org, account).await?;
    let seeded = seed_export_rows(&auth, account, org, person).await?;
    let out = fixture.directory.path().join("alice-export.json");

    run_export_with_hook(&cfg, &out).await?;
    assert_export_file(&out, account, org, &seeded)?;
    assert_event_and_inbox(&auth, internal, &cookie, account, org).await?;
    let mails = stub.wait_for_messages(1, Duration::from_secs(10)).await?;
    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to.as_deref(), Some("alice@example.com"));
    assert!(
        list_deliveries(auth.database.connection(), account)
            .await?
            .is_empty()
    );

    serving.abort();
    let _ = serving.await;
    let listed = run_act_list(&fixture, &cfg)?;
    assert!(
        listed.contains("account_export") && listed.contains("done"),
        "{listed}"
    );
    assert!(
        listed.contains("by=ops") && listed.contains(&format!("reason={REASON}")),
        "{listed}"
    );
    assert!(listed.contains(&account.to_string()), "{listed}");

    fixture.close().await;
    Ok(())
}

async fn run_export_with_hook(cfg: &ServerConfig, out: &Path) -> Result<()> {
    let hooks = OperatorHooks::default().account_records(Arc::new(|_tx, _id| {
        Box::pin(async {
            let mut map = Map::new();
            map.insert("marker".into(), json!("host-ok"));
            Ok(map)
        })
    }));
    let cmd = export_cmd(
        "alice@example.com",
        out,
        "ops",
        REASON,
        &["mailbox", "phone"],
    );
    Box::pin(
        Server::builder(cfg.clone())
            .operator(hooks)
            .command(cmd)
            .run(),
    )
    .await
}

fn assert_export_file(out: &Path, account: Uuid, org: Uuid, seeded: &Seeded) -> Result<()> {
    let raw = fs::read_to_string(out)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(out)?.permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "export file mode must be 0600");
    }
    for secret in [CLI_HASH, AGENT_HASH, SESSION_HASH, &seeded.device_hash] {
        assert!(!raw.contains(secret), "secret leaked into export: {secret}");
    }
    let doc: Value = serde_json::from_str(&raw)?;
    assert_eq!(doc["account"]["id"], account.to_string());
    assert_eq!(doc["host"]["marker"], "host-ok");
    let has = |key: &'static str, f: &dyn Fn(&Value) -> bool| -> Result<bool> {
        Ok(doc[key].as_array().context(key)?.iter().any(f))
    };
    assert!(has("addresses", &|a| a["address"] == "alice@example.com")?);
    assert!(has("sessions", &|s| {
        s["id"] == seeded.session_id.to_string()
    })?);
    assert!(has("linked_sign_ins", &|i| {
        i["id"] == seeded.identity_id.to_string()
    })?);
    assert!(has("cli_sign_ins", &|c| {
        c["id"] == seeded.cli_id.to_string()
    })?);
    assert!(has("agent_sign_ins", &|a| {
        a["id"] == seeded.agent_id.to_string() && a["client_name"] == "Test Agent"
    })?);
    let orgs = doc["orgs"].as_array().context("orgs")?;
    assert_eq!(
        orgs.len(),
        1,
        "personal namespace must be excluded: {orgs:?}"
    );
    assert_eq!(orgs[0]["tenant_id"], org.to_string());
    Ok(())
}

struct Seeded {
    session_id: Uuid,
    identity_id: Uuid,
    cli_id: Uuid,
    agent_id: Uuid,
    device_hash: String,
}

async fn seed_export_rows(
    auth: &AuthState,
    account: Uuid,
    org: Uuid,
    person: Uuid,
) -> Result<Seeded> {
    let now = Utc::now().fixed_offset();
    let (session_id, device_hash, identity_id) =
        seed_session_and_identity(auth, account, now).await?;
    let cli_id = seed_cli_sign_in(auth, account, org, person, now).await?;
    let agent_id = seed_agent_sign_in(auth, account, org, person, now).await?;
    Ok(Seeded {
        session_id,
        identity_id,
        cli_id,
        agent_id,
        device_hash,
    })
}

async fn seed_session_and_identity(
    auth: &AuthState,
    account: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<(Uuid, String, Uuid)> {
    let row = auth
        .database
        .connection()
        .query_one(&qeq("session", "id,device_hash", "account_id", account))
        .await?
        .context("missing session")?;
    let (session_id, device_hash): (Uuid, String) = (col(&row, 0)?, col(&row, 1)?);
    exec_update(
        &auth.database,
        Query::update()
            .table(Alias::new("session"))
            .value(Alias::new("refresh_token_hash"), SESSION_HASH)
            .and_where(Expr::col(Alias::new("account_id")).eq(account))
            .to_owned(),
    )
    .await?;
    let identity_id = Uuid::now_v7();
    let cols = ["account_id", "issuer", "subject", "linked_at", "id"];
    let vals = [
        account.into(),
        "https://issuer.example".into(),
        "sub-1".into(),
        now.into(),
        identity_id.into(),
    ];
    exec_insert(&auth.database, insert("account_identity", &cols, vals)).await?;
    Ok((session_id, device_hash, identity_id))
}

async fn seed_cli_sign_in(
    auth: &AuthState,
    account: Uuid,
    org: Uuid,
    person: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<Uuid> {
    let cli_id = Uuid::now_v7();
    let exp = (Utc::now() + ChronoDuration::days(1)).fixed_offset();
    let cols = [
        "id",
        "account_id",
        "tenant_id",
        "person_id",
        "device_name",
        "refresh_token_hash",
        "created_at",
        "last_used_at",
        "expires_at",
    ];
    let vals = [
        cli_id.into(),
        account.into(),
        org.into(),
        person.into(),
        "Laptop".into(),
        CLI_HASH.into(),
        now.into(),
        now.into(),
        exp.into(),
    ];
    exec_insert(&auth.database, insert("person_sign_in", &cols, vals)).await?;
    Ok(cli_id)
}

async fn seed_agent_sign_in(
    auth: &AuthState,
    account: Uuid,
    org: Uuid,
    person: Uuid,
    now: DateTime<FixedOffset>,
) -> Result<Uuid> {
    let (oauth_id, client_id, agent_id) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let exp = (Utc::now() + ChronoDuration::days(1)).fixed_offset();
    let c_cols = ["id", "client_id", "client_name", "metadata", "created_at"];
    let c_vals = [
        oauth_id.into(),
        client_id.into(),
        "Test Agent".into(),
        "{}".into(),
        now.into(),
    ];
    exec_insert(&auth.database, insert("oauth_client", &c_cols, c_vals)).await?;
    let a_cols = [
        "id",
        "account_id",
        "tenant_id",
        "oauth_client_id",
        "redirect_uri",
        "sponsor_person_id",
        "kind",
        "tool_name",
        "vendor_name",
        "vendor_strength",
        "posts",
        "refresh_token_hash",
        "refresh_expires_at",
        "created_at",
    ];
    let a_vals = [
        agent_id.into(),
        account.into(),
        org.into(),
        oauth_id.into(),
        "https://agent.example/cb".into(),
        person.into(),
        "tool".into(),
        "Planner".into(),
        "Vendor".into(),
        "self_described".into(),
        true.into(),
        AGENT_HASH.into(),
        exp.into(),
        now.into(),
    ];
    exec_insert(&auth.database, insert("agent_sign_in", &a_cols, a_vals)).await?;
    Ok(agent_id)
}

fn insert<const N: usize>(table: &str, cols: &[&str; N], vals: [SeaValue; N]) -> InsertStatement {
    Query::insert()
        .into_table(Alias::new(table))
        .columns(cols.iter().map(|c| Alias::new(*c)))
        .values_panic(vals.into_iter().map(Into::into))
        .to_owned()
}

async fn exec_insert(db: &Database, stmt: InsertStatement) -> Result<()> {
    db.write(async move |tx| tx.execute(&stmt).await)
        .await
        .map_err(Into::into)
        .map(|_| ())
}

async fn exec_update(db: &Database, stmt: UpdateStatement) -> Result<()> {
    db.write(async move |tx| tx.execute(&stmt).await)
        .await
        .map_err(Into::into)
        .map(|_| ())
}

async fn assert_event_and_inbox(
    auth: &AuthState,
    internal: SocketAddr,
    cookie: &str,
    account: Uuid,
    org: Uuid,
) -> Result<()> {
    let conn = auth.database.connection();
    let event_row = conn
        .query_one(&qeq("event", "metadata", "kind", "account.exported"))
        .await?
        .context("missing account.exported event")?;
    let meta: Value = col(&event_row, 0)?;
    assert!(meta.get("operator_act").is_some());
    assert!(meta.get("reason").is_none(), "event leaked reason: {meta}");

    let query = InboxQuery::builder()
        .account_id(account)
        .tenant_id(org)
        .limit(20_u64)
        .build();
    let notice = wait_until("account.exported inbox notice", || async {
        Ok(list_inbox(conn, &query)
            .await?
            .into_iter()
            .find(|row| row.type_key == "account.exported"))
    })
    .await?;
    assert!(!serde_json::to_string(&notice.fields)?.contains(REASON));

    let page = json_call(
        internal,
        ("GET", "/v1/namespaces/team/inbox"),
        cookie,
        Value::Null,
        200,
    )
    .await;
    let items = page["items"].as_array().context("inbox items")?;
    assert!(
        items
            .iter()
            .any(|item| item["text"].as_str().is_some_and(|t| t.contains(REASON))),
        "{items:?}"
    );
    Ok(())
}

fn strip_ref_env(mut remove: impl FnMut(&OsStr)) {
    for (key, _) in env::vars_os() {
        if key
            .to_string_lossy()
            .to_ascii_uppercase()
            .starts_with("LOREBAY_REF__")
        {
            remove(&key);
        }
    }
}

fn run_act_list(fixture: &Fixture, cfg: &ServerConfig) -> Result<String> {
    let exe = ensure_example_built()?;
    let config_path = fixture.directory.path().join("operator-config.json");
    let json = serde_json::to_vec(&json!({
        "database_url": cfg.database_url.as_ref().context("db url")?.expose(),
        "data_directory": cfg.data_directory,
        "org": { "bootstrap": false },
        "identity": {
            "hash_key": cfg.identity.hash_key.as_ref().context("hash key")?.expose(),
            "issuers": [{
                "issuer": "http://127.0.0.1:9",
                "jwks_uri": "http://127.0.0.1:9/jwks",
                "audience": "lorebay",
            }],
        },
        "storage": {
            "path": cfg.storage.path,
            "root": cfg.storage.root,
        },
    }))?;
    fs::write(&config_path, json)?;
    let mut command = Command::new(exe);
    strip_ref_env(|key| {
        command.env_remove(key);
    });
    let output = command
        .arg("--config")
        .arg(&config_path)
        .args(["act", "list", "--by", "ops", "--reason", "audit check"])
        .output()?;
    anyhow::ensure!(
        output.status.success(),
        "act list failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

async fn run_cmd(cfg: ServerConfig, cmd: ServerCommand) -> Result<()> {
    Box::pin(Server::builder(cfg).command(cmd).run()).await
}

fn export_cmd(account: &str, to: &Path, by: &str, reason: &str, proofs: &[&str]) -> ServerCommand {
    ServerCommand::Account {
        action: AccountAction::Export {
            account: account.to_owned(),
            to: to.to_path_buf(),
            by: by.to_owned(),
            reason: reason.to_owned(),
            proofs: proofs.iter().map(|s| (*s).to_owned()).collect(),
        },
    }
}

fn list_cmd(by: &str, reason: &str) -> ServerCommand {
    ServerCommand::Act {
        action: ActAction::List {
            by: by.to_owned(),
            reason: reason.to_owned(),
        },
    }
}

async fn account_id(auth: &AuthState, name: &str) -> Result<Uuid> {
    let row = auth
        .database
        .connection()
        .query_one(&qeq("account", "id", "name", name))
        .await?
        .context("missing account")?;
    col(&row, 0)
}

async fn org_person_id(auth: &AuthState, org: Uuid, account: Uuid) -> Result<Uuid> {
    let query = Query::select()
        .column(Alias::new("person_id"))
        .from(Alias::new("account_person"))
        .and_where(Expr::col(Alias::new("tenant_id")).eq(org))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    let row = auth
        .database
        .connection()
        .query_one(&query)
        .await?
        .context("missing account_person")?;
    col(&row, 0)
}

async fn act_count(db: &Database) -> Result<i64> {
    let row = db
        .connection()
        .query_one(
            &Query::select()
                .expr(Expr::col(Alias::new("id")).count())
                .from(Alias::new("operator_act"))
                .to_owned(),
        )
        .await?
        .context("missing count")?;
    col(&row, 0)
}

#[tokio::test]
async fn operator_export_refuses_account_erased_in_journal() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let service = object_store().await?;
    let journal = service.locked_bucket(LockMode::Compliance, 42).await?;
    let mut cfg = fixture.config.clone();
    cfg.storage.blob_store = BlobStoreKind::S3;
    cfg.storage.s3 = S3Config::builder()
        .bucket(service.bucket().to_owned())
        .journal_bucket(journal)
        .endpoint(service.endpoint().to_owned())
        .region(service.region().to_owned())
        .access_key_id(service.access_key_id().to_owned())
        .secret_access_key(service.secret_access_key().to_owned())
        .build();
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg.clone())).await?;
    let _alice = browser_session(internal, "alice").await;
    let account = give_address(&auth, "alice").await?;
    journal_and_drop_account_erasure(&cfg, &auth.database, account, None).await?;
    let out = fixture.directory.path().join("erased.json");
    let cmd = export_cmd(&account.to_string(), &out, "ops", REASON, &["m", "c"]);
    let err = run_cmd(cfg, cmd).await.unwrap_err();
    assert!(
        format!("{err:#}").contains("account is being deleted"),
        "expected deletion refusal after journal replay, got: {err:#}"
    );
    assert!(!out.exists());
    assert_eq!(act_count(&auth.database).await?, 0);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn journal_and_drop_account_erasure(
    cfg: &ServerConfig,
    database: &Database,
    account: Uuid,
    act_id: Option<Uuid>,
) -> Result<()> {
    let blobs = default_blob_store(&cfg.storage, &StorageSettings::default()).await?;
    let events = EventLog::new(Vec::new(), EventWake::default());
    let registry = ErasureRegistry::new(account_purge_functions(events), Vec::new())?;
    let erasure = Erasure {
        scope: Scope::builder()
            .kind(ScopeKind::Account)
            .id(account)
            .build(),
        tenant_id: None,
        space_id: None,
        cause: ErasureCause::Deletion,
        class: PurgeClass::Day,
    };
    let payload = match act_id {
        Some(act_id) => json!((account, Uuid::now_v7(), act_id)),
        None => json!((account, Uuid::now_v7())),
    };
    let parts = ErasureParts::from([("auth.account_deletion".into(), payload)]);
    let record = database
        .write(async |tx| erase(tx, &registry, &[erasure], &parts).await)
        .await?;
    let timeout = StorageSettings::default().storage_timeout;
    journal_entry(database, blobs.as_ref(), timeout, &record).await?;
    database
        .write(async |tx| {
            for table in ["purge_rows", "erasure_tombstones", "erasure_entries"] {
                tx.execute(&Query::delete().from_table(Alias::new(table)).to_owned())
                    .await?;
            }
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

#[tokio::test]
async fn operator_export_hides_erased_org_names() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg.clone())).await?;
    let _cookie = browser_session(internal, "alice").await;
    let account = give_address(&auth, "alice").await?;
    let org = create_org(
        &auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Doomed Org".to_owned(),
                TenantSlug::try_from("doomed".to_owned())?,
            )?)
            .creator(account)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    let org_id = Uuid::parse_str(&org.tenant.id)?;
    let person = org_person_id(&auth, org_id, account).await?;
    delete_org_tenant(&auth, None, &org.tenant.id).await?;
    let now = Utc::now().fixed_offset();
    // Simulate restored sign-in rows awaiting purge for the deleted org.
    let cli_id = seed_cli_sign_in(&auth, account, org_id, person, now).await?;
    let agent_id = seed_agent_sign_in(&auth, account, org_id, person, now).await?;
    let out = fixture.directory.path().join("deleted-org.json");
    let cmd = export_cmd(&account.to_string(), &out, "ops", REASON, &["m", "c"]);
    run_cmd(cfg, cmd).await?;
    let doc: Value = serde_json::from_str(&fs::read_to_string(&out)?)?;
    let deleted = doc["orgs"]
        .as_array()
        .context("orgs")?
        .iter()
        .find(|o| o["tenant_id"] == org.tenant.id)
        .context("missing deleted org")?;
    assert_eq!(deleted["state"], "tenant_deleting");
    assert_eq!(deleted["slug"], Value::Null);
    assert_eq!(deleted["role"], Value::Null);
    assert_eq!(deleted["name"], Value::Null);
    let cli = doc["cli_sign_ins"]
        .as_array()
        .context("cli")?
        .iter()
        .find(|c| c["id"] == cli_id.to_string())
        .context("missing cli")?;
    assert_eq!(cli["device_name"], Value::Null);
    let agent = doc["agent_sign_ins"]
        .as_array()
        .context("agents")?
        .iter()
        .find(|a| a["id"] == agent_id.to_string())
        .context("missing agent")?;
    assert_eq!(agent["client_id"], Value::Null);
    assert_eq!(agent["client_name"], Value::Null);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_export_refuses_finish_when_included_org_deleted() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg)).await?;
    let _cookie = browser_session(internal, "alice").await;
    let account = give_address(&auth, "alice").await?;
    let org = create_org(
        &auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Race Org".to_owned(),
                TenantSlug::try_from("race-org".to_owned())?,
            )?)
            .creator(account)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    let now = auth.clock.now();
    let input = RecordExportInput::builder()
        .account_id(account)
        .expected_email_key(None)
        .proof_one("mailbox")
        .proof_two("phone")
        .by_name("ops")
        .reason(REASON)
        .now(now)
        .build();
    let (act_id, binding) = record_export(&auth.database, &auth.library, input).await?;
    let read_tx = begin_read(auth.database.connection()).await?;
    let core = read_account_export_in(&read_tx, &binding, now).await?;
    read_tx.commit().await?;
    delete_org_tenant(&auth, None, &org.tenant.id).await?;
    let finish = FinishExportInput::builder()
        .act_id(act_id)
        .binding(binding)
        .live_tenants(core.live_tenants)
        .now(now)
        .build();
    let err = finish_export(&auth.database, &auth.library, finish)
        .await
        .unwrap_err();
    assert!(
        format!("{err:#}").contains("deleted during export"),
        "{err:#}"
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[derive(Clone)]
struct TestClock(Arc<Mutex<SystemTime>>);

impl TestClock {
    fn new(at: SystemTime) -> Self {
        Self(Arc::new(Mutex::new(at)))
    }
    fn advance(&self, delta: Duration) {
        *self.0.lock().unwrap() += delta;
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap()
    }
}

#[derive(Clone, Copy)]
enum RefuseMode {
    Allow,
    Preview,
}

struct RefuseDelete {
    inner: Unlimited,
    mode: RefuseMode,
}

impl RefuseDelete {
    fn new(mode: RefuseMode) -> Self {
        Self {
            inner: Unlimited::new(AuditLog::Off),
            mode,
        }
    }
}

fn delete_refusal() -> Refusal {
    Refusal::builder()
        .kind(RefusalKind::Rule)
        .code("account.blocked")
        .sentence(verbatim("Account deletion blocked by host."))
        .build()
}

impl Entitlements for RefuseDelete {
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if matches!(self.mode, RefuseMode::Allow) && ask.operation == WriteOperation::DeleteAccount
        {
            return async { Ok(Allowance::Refused(delete_refusal())) }.boxed();
        }
        self.inner.allow(tx, ask)
    }
    fn audit_enabled<'a>(
        &'a self,
        conn: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        self.inner.audit_enabled(conn, tenant_id, at)
    }
    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: match self.mode {
                RefuseMode::Allow => &[WriteOperation::DeleteAccount],
                RefuseMode::Preview => &[],
            },
        }
    }
    fn limits<'a>(
        &'a self,
        conn: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        self.inner.limits(conn, subject)
    }
    fn preview<'a>(
        &'a self,
        conn: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        if matches!(self.mode, RefuseMode::Preview)
            && ask.operation == WriteOperation::DeleteAccount
        {
            return async {
                Ok(Preview {
                    refusal: Some(delete_refusal()),
                    ..Preview::default()
                })
            }
            .boxed();
        }
        self.inner.preview(conn, ask)
    }
    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        self.inner.check_store(tx, store)
    }
    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.inner.settle_store(tx, store_id, size, origin)
    }
    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.inner.free_bytes(tx, freed, origin)
    }
}

fn close_cmd(account: &str, by: &str, reason: &str, proofs: &[&str]) -> ServerCommand {
    ServerCommand::Account {
        action: AccountAction::Close {
            account: account.to_owned(),
            by: by.to_owned(),
            reason: reason.to_owned(),
            proofs: proofs.iter().map(|s| (*s).to_owned()).collect(),
        },
    }
}

fn finish_cmd(act: Uuid, by: &str, reason: &str) -> ServerCommand {
    ServerCommand::Act {
        action: ActAction::Finish {
            act: act.to_string(),
            by: by.to_owned(),
            reason: reason.to_owned(),
        },
    }
}

fn cancel_cmd(act: Uuid, by: &str, reason: &str) -> ServerCommand {
    ServerCommand::Act {
        action: ActAction::Cancel {
            act: act.to_string(),
            by: by.to_owned(),
            reason: reason.to_owned(),
        },
    }
}

async fn run_cmd_clock(cfg: ServerConfig, cmd: ServerCommand, clock: &TestClock) -> Result<()> {
    Box::pin(
        Server::builder(cfg)
            .clock(Arc::new(clock.clone()))
            .command(cmd)
            .run(),
    )
    .await
}

async fn create_db_account(auth: &AuthState, name: &str, email: &str) -> Result<Uuid> {
    let raw = auth
        .account_store()
        .create(
            None,
            NewAccount::builder()
                .username(name)
                .email(Some(email.to_owned()))
                .password(Some(Secret::from("test-password".to_owned())))
                .build(),
        )
        .await?;
    let id = Uuid::parse_str(&raw)?;
    AccountInbound::new(auth.clone())
        .change_account_email(id, email, DateTime::<Utc>::from(auth.clock.now()))
        .await?;
    Ok(id)
}

async fn rejecting_mail_url() -> Result<Url> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?;
    let app = Router::new().route(
        "/v3/{domain}/messages",
        post(|| async { StatusCode::BAD_REQUEST }),
    );
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(Url::parse(&format!("http://{addr}"))?)
}

async fn start_close_act(auth: &AuthState, account: Uuid, clock: &TestClock) -> Result<Uuid> {
    let started = start_account_close(
        &auth.database,
        &auth.library,
        StartCloseInput::builder()
            .account_id(account)
            .expected_email_key(None)
            .proof_one("mailbox")
            .proof_two("phone")
            .by_name("ops")
            .reason(REASON)
            .now(clock.now())
            .build(),
    )
    .await?;
    lorebay_auth::mark_close_mailed(&auth.database, &auth.library, started.act.id, clock.now())
        .await?;
    Ok(started.act.id)
}

async fn act_email_key(db: &Database, act_id: Uuid) -> Result<Option<String>> {
    let row = db
        .connection()
        .query_one(&qeq("operator_act", "email_key", "id", act_id))
        .await?
        .context("missing operator_act row")?;
    col(&row, 0)
}

async fn latest_close_act(db: &Database, account: Uuid) -> Result<lorebay_auth::OperatorAct> {
    list_operator_acts(db)
        .await?
        .into_iter()
        .rev()
        .find(|a| a.account_id == Some(account) && a.command == "account_close")
        .context("missing account_close act")
}

#[tokio::test]
async fn operator_close_refuses_bad_proofs_missing_mail_and_deduplicates_starts() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    let clock = TestClock::new(SystemTime::now());
    let (serving, _internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let account = create_db_account(&auth, "alice", "alice@example.com").await?;
    serving.abort();
    let _ = serving.await;

    assert_close_prechecks_refuse(&mut cfg, &stub, &auth, &clock).await?;
    assert_close_deduplicates(&fixture, &cfg, &stub, &auth, (account, &clock)).await?;
    assert_refused_mail_and_hold_block(&cfg, &auth, &clock).await?;

    fixture.close().await;
    Ok(())
}

async fn assert_close_prechecks_refuse(
    cfg: &mut ServerConfig,
    stub: &MailStub,
    auth: &AuthState,
    clock: &TestClock,
) -> Result<()> {
    let two = close_cmd("alice@example.com", "ops", REASON, &["m", "c"]);
    cfg.help_email = Some("help@example.com".into());
    let no_notifier = run_cmd_clock(cfg.clone(), two.clone(), clock)
        .await
        .unwrap_err();
    assert!(
        format!("{no_notifier:#}").contains("Security email notifier"),
        "{no_notifier:#}"
    );
    cfg.help_email = None;
    configure_security_email(cfg, stub)?;
    let no_help = run_cmd_clock(cfg.clone(), two, clock).await.unwrap_err();
    assert!(format!("{no_help:#}").contains("help_email"), "{no_help:#}");
    cfg.help_email = Some("help@example.com".into());
    let one = close_cmd("alice@example.com", "ops", REASON, &["only-one"]);
    let bad_proof = run_cmd_clock(cfg.clone(), one, clock).await.unwrap_err();
    assert!(format!("{bad_proof:#}").contains("proof"), "{bad_proof:#}");
    assert_eq!(act_count(&auth.database).await?, 0);
    Ok(())
}

async fn run_close_cli(exe: &Path, config_path: &Path, account: &str) -> Result<Uuid> {
    let mut command = AsyncCommand::new(exe);
    strip_ref_env(|key| {
        command.env_remove(key);
    });
    let output = command
        .arg("--config")
        .arg(config_path)
        .args([
            "account", "close", account, "--by", "ops", "--reason", REASON, "--proof", "mailbox",
            "--proof", "phone",
        ])
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "account close failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout)?;
    let raw = stdout
        .split_whitespace()
        .find_map(|tok| tok.strip_prefix("act="))
        .with_context(|| format!("missing act= in {stdout}"))?;
    Ok(Uuid::parse_str(raw)?)
}

fn write_close_config(fixture: &Fixture, cfg: &ServerConfig) -> Result<PathBuf> {
    let config_path = fixture.directory.path().join("close-config.json");
    let json = serde_json::to_vec(&json!({
        "database_url": cfg.database_url.as_ref().context("db url")?.expose(),
        "data_directory": cfg.data_directory,
        "help_email": cfg.help_email,
        "bases": { "web": "http://localhost:8080" },
        "org": { "bootstrap": false },
        "identity": {
            "hash_key": cfg.identity.hash_key.as_ref().context("hash key")?.expose(),
            "issuers": [{
                "issuer": "http://127.0.0.1:9",
                "jwks_uri": "http://127.0.0.1:9/jwks",
                "audience": "lorebay",
            }],
        },
        "notifier": &cfg.notifier,
        "storage": {
            "path": cfg.storage.path,
            "root": cfg.storage.root,
        },
    }))?;
    fs::write(&config_path, json)?;
    Ok(config_path)
}

async fn assert_postgres_close_race(auth: &AuthState, clock: &TestClock) -> Result<()> {
    let carol = create_db_account(auth, "carol", "carol@example.com").await?;
    let held = hold_row(
        auth.database.connection(),
        "account",
        ("id", carol),
        LockType::Update,
    )
    .await?;
    let make_input = || {
        StartCloseInput::builder()
            .account_id(carol)
            .expected_email_key(None)
            .proof_one("mailbox")
            .proof_two("phone")
            .by_name("ops")
            .reason(REASON)
            .now(clock.now())
            .build()
    };
    let (db1, lib1, i1) = (auth.database.clone(), auth.library.clone(), make_input());
    let (db2, lib2, i2) = (auth.database.clone(), auth.library.clone(), make_input());
    let mut t1 = tokio::spawn(async move { start_account_close(&db1, &lib1, i1).await });
    let mut t2 = tokio::spawn(async move { start_account_close(&db2, &lib2, i2).await });
    let waiting = wait_for_database_lock_waiters(auth.database.connection(), 2, |queries| {
        queries
            .iter()
            .all(|query| query.contains("\"account\"") && query.contains("FOR NO KEY UPDATE"))
    });
    tokio::select! {
        res = waiting => res?,
        early = &mut t1 => panic!("first start_account_close exited before lock: {early:?}"),
        early = &mut t2 => panic!("second start_account_close exited before lock: {early:?}"),
    }
    held.rollback().await?;
    let (s1, s2) = (t1.await??, t2.await??);
    assert_eq!(s1.act.id, s2.act.id);
    assert_ne!(s1.created, s2.created);
    let count = list_operator_acts(&auth.database)
        .await?
        .into_iter()
        .filter(|act| act.account_id == Some(carol) && act.command == "account_close")
        .count();
    assert_eq!(count, 1);
    Ok(())
}

async fn assert_close_deduplicates(
    fixture: &Fixture,
    cfg: &ServerConfig,
    stub: &MailStub,
    auth: &AuthState,
    (account, clock): (Uuid, &TestClock),
) -> Result<()> {
    let exe = ensure_example_built()?;
    let config_path = write_close_config(fixture, cfg)?;
    let id1 = run_close_cli(&exe, &config_path, "alice@example.com").await?;
    assert_eq!(act_count(&auth.database).await?, 1);
    let first = latest_close_act(&auth.database, account).await?;
    assert_eq!(first.id, id1);
    assert_eq!(first.state, "waiting");
    assert!(first.wait_started_at.is_some());
    let mails = stub.messages();
    assert_eq!(mails.len(), 1);
    assert_eq!(
        mails[0].fields.get("h:Reply-To").map(String::as_str),
        Some("help@example.com")
    );
    let id2 = run_close_cli(&exe, &config_path, "alice@example.com").await?;
    assert_eq!(id2, id1);
    assert_eq!(act_count(&auth.database).await?, 1);
    assert_eq!(stub.messages().len(), 1);
    if auth.database.connection().get_database_backend() == DbBackend::Postgres {
        assert_postgres_close_race(auth, clock).await?;
    }
    Ok(())
}

async fn assert_refused_mail_and_hold_block(
    cfg: &ServerConfig,
    auth: &AuthState,
    clock: &TestClock,
) -> Result<()> {
    let bob = create_db_account(auth, "bob", "bob@example.com").await?;
    let mut bad_cfg = cfg.clone();
    bad_cfg.notifier.mailgun_api_url = Some(rejecting_mail_url().await?);
    let cmd = close_cmd("bob@example.com", "ops", REASON, &["m", "p"]);
    run_cmd_clock(bad_cfg, cmd.clone(), clock).await?;
    let bob_act = latest_close_act(&auth.database, bob).await?;
    assert!(bob_act.wait_started_at.is_none());
    clock.advance(Duration::from_secs(7 * 86_400));
    assert!(
        run_cmd_clock(cfg.clone(), finish_cmd(bob_act.id, "ops", "go"), clock)
            .await
            .is_err()
    );
    let hold = ServerCommand::try_parse_from(["lorebayd", "restore", "hold"])?;
    run_cmd_clock(cfg.clone(), hold, clock).await?;
    assert!(run_cmd_clock(cfg.clone(), cmd, clock).await.is_err());
    Ok(())
}

#[tokio::test]
async fn operator_close_finish_refuses_early_use_address_change_cancel_and_deletion_rules()
-> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let account = create_db_account(&auth, "alice", "alice@example.com").await?;
    let act_id = start_close_act(&auth, account, &clock).await?;

    assert_early_and_host_refuse(&cfg, act_id, &clock).await?;
    assert_use_and_cancel_refuse(&cfg, internal, &auth, (account, act_id), &clock).await?;
    assert_address_release_and_users_file(&fixture, &cfg, &auth, account, &clock).await?;

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn assert_early_and_host_refuse(
    cfg: &ServerConfig,
    act_id: Uuid,
    clock: &TestClock,
) -> Result<()> {
    clock.advance(Duration::from_secs(6 * 86_400));
    assert!(
        run_cmd_clock(cfg.clone(), finish_cmd(act_id, "ops", "early"), clock)
            .await
            .is_err()
    );
    clock.advance(Duration::from_secs(86_400));
    let blocked = Server::builder(cfg.clone())
        .clock(Arc::new(clock.clone()))
        .entitlements(Arc::new(RefuseDelete::new(RefuseMode::Allow)))
        .command(finish_cmd(act_id, "ops", "host"))
        .run();
    let err = Box::pin(blocked).await.unwrap_err();
    assert!(
        format!("{err:#}").contains("Account deletion blocked by host."),
        "{err:#}"
    );
    let preview_blocked = Server::builder(cfg.clone())
        .clock(Arc::new(clock.clone()))
        .entitlements(Arc::new(RefuseDelete::new(RefuseMode::Preview)))
        .command(finish_cmd(act_id, "ops", "preview"))
        .run();
    let preview_err = Box::pin(preview_blocked).await.unwrap_err();
    assert!(
        format!("{preview_err:#}").contains("host preview"),
        "{preview_err:#}"
    );
    Ok(())
}

async fn assert_use_and_cancel_refuse(
    cfg: &ServerConfig,
    internal: SocketAddr,
    auth: &AuthState,
    (account, act_id): (Uuid, Uuid),
    clock: &TestClock,
) -> Result<()> {
    let cancel = cancel_cmd(act_id, "canceller", "person replied");
    run_cmd_clock(cfg.clone(), cancel, clock).await?;
    let cancelled = latest_close_act(&auth.database, account).await?;
    assert_eq!(cancelled.state, "cancelled");
    assert!(cancelled.used_at.is_none());
    assert_eq!(cancelled.decided_by_name.as_deref(), Some("canceller"));
    assert_eq!(cancelled.decided_reason.as_deref(), Some("person replied"));
    let after = run_cmd_clock(cfg.clone(), finish_cmd(act_id, "ops", "after"), clock)
        .await
        .unwrap_err();
    assert!(format!("{after:#}").contains("not waiting"), "{after:#}");

    let act_login = start_close_act(auth, account, clock).await?;
    let cookie = browser_session(internal, "alice@example.com").await;
    assert!(
        latest_close_act(&auth.database, account)
            .await?
            .used_at
            .is_some()
    );
    run_cmd_clock(cfg.clone(), cancel_cmd(act_login, "ops", "reset"), clock).await?;

    let act_use = start_close_act(auth, account, clock).await?;
    assert!(
        latest_close_act(&auth.database, account)
            .await?
            .used_at
            .is_none()
    );
    json_call(
        internal,
        ("GET", "/v1/me/sessions"),
        &cookie,
        Value::Null,
        200,
    )
    .await;
    assert!(
        latest_close_act(&auth.database, account)
            .await?
            .used_at
            .is_some()
    );
    clock.advance(Duration::from_secs(7 * 86_400));
    let used = run_cmd_clock(cfg.clone(), finish_cmd(act_use, "ops", "used"), clock)
        .await
        .unwrap_err();
    assert!(
        format!("{used:#}").contains("signed in or used"),
        "{used:#}"
    );
    run_cmd_clock(cfg.clone(), cancel_cmd(act_use, "ops", "reset"), clock).await?;
    Ok(())
}

async fn assert_address_release_and_users_file(
    fixture: &Fixture,
    cfg: &ServerConfig,
    auth: &AuthState,
    account: Uuid,
    clock: &TestClock,
) -> Result<()> {
    let act_move = start_close_act(auth, account, clock).await?;
    let before_key = act_email_key(&auth.database, act_move).await?;
    clock.advance(Duration::from_secs(7 * 86_400));
    let inbound = AccountInbound::new(auth.clone());
    inbound
        .change_account_email(
            account,
            "new@example.com",
            DateTime::<Utc>::from(clock.now()),
        )
        .await?;
    inbound
        .change_account_email(
            account,
            "alice@example.com",
            DateTime::<Utc>::from(clock.now()),
        )
        .await?;
    let moved = latest_close_act(&auth.database, account).await?;
    assert_eq!(moved.id, act_move);
    assert_eq!(moved.state, "cancelled");
    assert_eq!(moved.decided_by_name.as_deref(), Some("email_change"));
    assert_eq!(act_email_key(&auth.database, act_move).await?, before_key);
    assert!(
        run_cmd_clock(cfg.clone(), finish_cmd(act_move, "ops", "moved"), clock)
            .await
            .is_err()
    );
    let act_live = start_close_act(auth, account, clock).await?;
    clock.advance(Duration::from_secs(7 * 86_400));
    let mut uf_cfg = cfg.clone();
    uf_cfg.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["eve"],
    ));
    let uf_err = run_cmd_clock(uf_cfg, finish_cmd(act_live, "ops", "uf"), clock)
        .await
        .unwrap_err();
    assert!(format!("{uf_err:#}").contains("users-file"), "{uf_err:#}");
    let tx = auth.database.begin_write().await?;
    let count = cancel_waiting_operator_acts_in(&tx, clock.now()).await?;
    auth.database.commit_write(tx).await?;
    assert_eq!(count, 1);
    let released = latest_close_act(&auth.database, account).await?;
    assert_eq!(released.state, "cancelled");
    assert_eq!(released.decided_by_name.as_deref(), Some("restore_release"));
    let actors = operator_act_actors_in(auth.database.connection(), &[released.id]).await?;
    let actor = actors.get(&released.id).context("missing actor")?;
    assert_eq!(actor.name, "ops");
    assert_eq!(actor.reason, REASON);
    Ok(())
}

#[tokio::test]
async fn operator_close_finish_deletes_account_and_records_operator_audit_and_act_list()
-> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.audit = true;
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let (alice, alice_ns, act_id) = seed_acme_close(&auth, internal, &clock).await?;
    serving.abort();
    let _ = serving.await;

    clock.advance(Duration::from_secs(7 * 86_400));
    let finish = finish_cmd(act_id, "finisher", "wait elapsed");
    run_cmd_clock(cfg.clone(), finish, &clock).await?;
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock))).await?;
    assert_account_removed_and_event(&auth, alice, alice_ns, act_id).await?;
    assert_operator_audit_json_and_csv(internal).await?;
    serving.abort();
    let _ = serving.await;
    let listed = run_act_list(&fixture, &cfg)?;
    let line = listed
        .lines()
        .find(|line| line.contains(&act_id.to_string()))
        .context("missing act_id in act list output")?;
    for expected in [
        "finished account_close",
        "by=ops",
        &format!("reason={REASON}"),
        "decided_by=finisher",
        "decided_reason=wait elapsed",
    ] {
        assert!(line.contains(expected), "missing {expected} in {line}");
    }
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_close_refusal_does_not_migrate_empty_database() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::unmigrated().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    let no_help = close_cmd("alice@example.com", "ops", REASON, &["m", "c"]);
    configure_security_email(&mut cfg, &stub)?;
    assert!(run_cmd(cfg.clone(), no_help).await.is_err());
    cfg.help_email = Some("help@example.com".into());
    let one_proof = close_cmd("alice@example.com", "ops", REASON, &["only-one"]);
    assert!(run_cmd(cfg.clone(), one_proof).await.is_err());
    let url = cfg.database_url.as_ref().context("db url")?.expose();
    let db = Database::connect(&DatabaseOptions::from_url(url.to_owned().into())?).await?;
    let exists = db
        .connection()
        .query_one(
            &Query::select()
                .column(Alias::new("table_name"))
                .from((Alias::new("information_schema"), Alias::new("tables")))
                .and_where(Expr::col(Alias::new("table_name")).eq("operator_act"))
                .to_owned(),
        )
        .await;
    let has_table = match exists {
        Ok(row) => row.is_some(),
        Err(_) => db
            .connection()
            .query_one(
                &Query::select()
                    .column(Alias::new("name"))
                    .from(Alias::new("sqlite_master"))
                    .and_where(Expr::col(Alias::new("type")).eq("table"))
                    .and_where(Expr::col(Alias::new("name")).eq("operator_act"))
                    .to_owned(),
            )
            .await?
            .is_some(),
    };
    assert!(!has_table, "rejected close migrated empty database");
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_close_journal_replay_preserves_operator_act() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let service = object_store().await?;
    let journal = service.locked_bucket(LockMode::Compliance, 42).await?;
    let mut cfg = fixture.config.clone();
    cfg.storage.blob_store = BlobStoreKind::S3;
    cfg.storage.s3 = S3Config::builder()
        .bucket(service.bucket().to_owned())
        .journal_bucket(journal)
        .endpoint(service.endpoint().to_owned())
        .region(service.region().to_owned())
        .access_key_id(service.access_key_id().to_owned())
        .secret_access_key(service.secret_access_key().to_owned())
        .build();
    let clock = TestClock::new(SystemTime::now());
    let (serving, _internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let account = create_db_account(&auth, "alice", "alice@example.com").await?;
    let act_id = start_close_act(&auth, account, &clock).await?;
    serving.abort();
    let _ = serving.await;
    journal_and_drop_account_erasure(&cfg, &auth.database, account, Some(act_id)).await?;
    let out = fixture.directory.path().join("replayed.json");
    let cmd = export_cmd(&account.to_string(), &out, "ops", REASON, &["m", "c"]);
    let err = run_cmd(cfg, cmd).await.unwrap_err();
    assert!(
        format!("{err:#}").contains("account is being deleted"),
        "{err:#}"
    );
    let change_row = auth
        .database
        .connection()
        .query_one(&qeq(
            "account_change",
            "operator_act_id",
            "account_id",
            account,
        ))
        .await?
        .context("missing replayed account_change")?;
    let stored_act: Option<Uuid> = col(&change_row, 0)?;
    assert_eq!(stored_act, Some(act_id));
    let event_row = auth
        .database
        .connection()
        .query_one(&qeq(
            "event",
            "metadata",
            "kind",
            "account.deletion_started",
        ))
        .await?
        .context("missing replayed account.deletion_started event")?;
    let meta: Value = col(&event_row, 0)?;
    assert_eq!(meta["operator_act"], act_id.to_string());
    fixture.close().await;
    Ok(())
}

async fn seed_acme_close(
    auth: &AuthState,
    internal: SocketAddr,
    clock: &TestClock,
) -> Result<(Uuid, Uuid, Uuid)> {
    let alice = create_db_account(auth, "alice", "alice@example.com").await?;
    let bob = create_db_account(auth, "bob", "bob@example.com").await?;
    let created = create_org(
        auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Acme".to_owned(),
                TenantSlug::try_from("acme".to_owned())?,
            )?)
            .creator(bob)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    let org = Uuid::parse_str(&created.tenant.id)?;
    let bob_token = browser_session(internal, "bob@example.com").await;
    let bob_caller = session_caller(auth, &bob_token, "acme").await?;
    add_org_person(
        auth,
        OrgPersonJoin::builder()
            .tenant_id(org)
            .actor_account_id(bob)
            .target_account_id(alice)
            .username("alice")
            .name("Alice")
            .role(OrgRole::Member)
            .caller(bob_caller)
            .build(),
    )
    .await?;
    let act_id = start_close_act(auth, alice, clock).await?;
    let ns_row = auth
        .database
        .connection()
        .query_one(&qeq("account", "namespace_tenant_id", "id", alice))
        .await?
        .context("missing alice")?;
    Ok((alice, col(&ns_row, 0)?, act_id))
}

async fn wait_until<T, F, Fut>(label: &str, mut check: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Option<T>>>,
{
    timeout(Duration::from_secs(60), async {
        loop {
            if let Some(value) = check().await? {
                return Ok::<_, anyhow::Error>(value);
            }
            yield_now().await;
        }
    })
    .await
    .with_context(|| format!("timed out waiting for {label}"))?
}

async fn assert_account_removed_and_event(
    auth: &AuthState,
    alice: Uuid,
    alice_ns: Uuid,
    act_id: Uuid,
) -> Result<()> {
    wait_until("account removal", || async {
        let row = auth
            .database
            .connection()
            .query_one(&qeq("account", "id", "id", alice))
            .await?;
        Ok(row.is_none().then_some(()))
    })
    .await?;
    let ns_left = auth
        .database
        .connection()
        .query_one(&qeq("space_tenant", "deleted_at", "id", alice_ns))
        .await?
        .context("missing personal namespace tombstone")?;
    let ns_deleted_at: Option<DateTime<FixedOffset>> = col(&ns_left, 0)?;
    assert!(ns_deleted_at.is_some());
    let started_event = auth
        .database
        .connection()
        .query_one(&qeq(
            "event",
            "actor,metadata",
            "kind",
            "account.deletion_started",
        ))
        .await?
        .context("missing account.deletion_started event")?;
    let actor: Option<Value> = col(&started_event, 0)?;
    let meta: Value = col(&started_event, 1)?;
    assert!(actor.is_none());
    assert_eq!(meta["operator_act"], act_id.to_string());
    Ok(())
}

async fn assert_operator_audit_json_and_csv(internal: SocketAddr) -> Result<()> {
    let bob_token = browser_session(internal, "bob@example.com").await;
    let page = wait_until("operator audit entry", || async {
        let page = json_call(
            internal,
            ("GET", "/v1/namespaces/acme/audit-events"),
            &bob_token,
            Value::Null,
            200,
        )
        .await;
        let hit = page["items"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|item| item["actor"]["kind"] == "operator");
        Ok(hit.then_some(page))
    })
    .await?;
    let op_item = page["items"]
        .as_array()
        .context("items")?
        .iter()
        .find(|item| item["actor"]["kind"] == "operator")
        .context("missing operator audit item")?;
    assert_eq!(
        op_item["actor"],
        json!({"kind": "operator", "name": "finisher", "reason": "wait elapsed"})
    );
    let csv = Client::builder()
        .no_proxy()
        .build()?
        .get(format!("http://{internal}/v1/namespaces/acme/audit-events"))
        .bearer_auth(&bob_token)
        .header("Accept", "text/csv")
        .send()
        .await?
        .text()
        .await?;
    assert!(
        csv.contains("actor_operator_name,actor_operator_reason"),
        "{csv}"
    );
    assert!(csv.contains(",operator,"), "{csv}");
    assert!(csv.contains(",finisher,wait elapsed"), "{csv}");
    Ok(())
}

async fn session_caller(auth: &AuthState, bearer: &str, namespace: &str) -> Result<Caller> {
    use axum::extract::FromRequestParts as _;
    let (mut parts, ()) = Request::builder()
        .uri(format!("/namespaces/{namespace}/people"))
        .extension(ListenerKind::Internal)
        .extension(TargetNamespace(namespace.to_owned()))
        .header("authorization", format!("Bearer {bearer}"))
        .body(())?
        .into_parts();
    Ok(VerifiedCaller::from_request_parts(&mut parts, auth)
        .await
        .map_err(|error| anyhow::anyhow!("session refused: {error:?}"))?
        .library_caller())
}

#[tokio::test]
async fn org_owner_finish_refused_early_and_after_admin_sign_in() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.org.bootstrap = false;
    cfg.help_email = Some("help@example.com".to_owned());
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    configure_security_email(&mut cfg, &stub)?;
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let (org, target) = seed_org_owner(&auth).await?;
    run_cmd_clock(cfg.clone(), owner_cmd(org, target)?, &clock).await?;
    let act = owner_act(&auth, org).await?;
    let mails = stub.wait_for_messages(2, Duration::from_secs(60)).await?;
    for address in ["alice@example.com", "bob@example.com"] {
        assert!(mails.iter().any(|mail| mail.to.as_deref() == Some(address)));
    }
    let early = run_cmd_clock(cfg.clone(), finish_cmd(act, "ops", "early"), &clock)
        .await
        .unwrap_err();
    assert!(format!("{early:#}").contains("wait"), "{early:#}");
    let _bob = browser_session(internal, "bob@example.com").await;
    clock.advance(Duration::from_secs(7 * 86_400));
    let used = run_cmd_clock(cfg.clone(), finish_cmd(act, "ops", "elapsed"), &clock)
        .await
        .unwrap_err();
    assert!(format!("{used:#}").contains("used"), "{used:#}");
    serving.abort();
    let _ = serving.await;
    let listed = run_act_list(&fixture, &cfg)?;
    for expected in ["waiting org_owner", "by=ops", REASON, &format!("org={org}")] {
        assert!(listed.contains(expected), "{listed}");
    }
    fixture.close().await;
    Ok(())
}

fn owner_cmd(org: Uuid, account: Uuid) -> Result<ServerCommand> {
    Ok(ServerCommand::try_parse_from([
        "lorebayd",
        "org",
        "owner",
        &org.to_string(),
        &account.to_string(),
        "--by",
        "ops",
        "--reason",
        REASON,
        "--proof",
        "prior contract",
        "--proof",
        "phone verification",
    ])?)
}

async fn seed_org_owner(auth: &AuthState) -> Result<(Uuid, Uuid)> {
    let target = create_db_account(auth, "alice", "alice@example.com").await?;
    let admin = create_db_account(auth, "bob", "bob@example.com").await?;
    let created = create_org(
        auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Acme".to_owned(),
                TenantSlug::try_from("acme".to_owned())?,
            )?)
            .creator(admin)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    Ok((Uuid::parse_str(&created.tenant.id)?, target))
}

async fn owner_act(auth: &AuthState, org: Uuid) -> Result<Uuid> {
    list_operator_acts(&auth.database)
        .await?
        .into_iter()
        .find(|act| act.command == "org_owner" && act.tenant_id == Some(org))
        .map(|act| act.id)
        .with_context(|| format!("missing owner act for {org}"))
}

#[tokio::test]
async fn org_owner_finish_makes_account_admin_and_tells_admins() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.org.bootstrap = false;
    cfg.help_email = Some("help@example.com".to_owned());
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    configure_security_email(&mut cfg, &stub)?;
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let (org, target) = seed_org_owner(&auth).await?;
    run_cmd_clock(cfg.clone(), owner_cmd(org, target)?, &clock).await?;
    let act = owner_act(&auth, org).await?;
    clock.advance(Duration::from_secs(7 * 86_400));
    run_cmd_clock(cfg.clone(), finish_cmd(act, "finisher", "elapsed"), &clock).await?;
    let token = browser_session(internal, "alice@example.com").await;
    let body: Value = Client::new()
        .get(format!("http://{internal}/v1/namespaces/acme/people"))
        .bearer_auth(token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    assert!(
        body["items"]
            .as_array()
            .context("missing people")?
            .iter()
            .any(|person| person["username"] == "alice" && person["role"] == "admin"),
        "{body}"
    );
    let mails = stub.wait_for_messages(3, Duration::from_secs(60)).await?;
    assert_eq!(
        mails.last().and_then(|mail| mail.to.as_deref()),
        Some("bob@example.com")
    );
    assert!(
        mails
            .last()
            .and_then(|mail| mail.text.as_deref())
            .context("missing done mail")?
            .contains("gave Acme a new admin")
    );
    serving.abort();
    let _ = serving.await;
    let listed = run_act_list(&fixture, &cfg)?;
    assert!(listed.contains("finished org_owner"), "{listed}");
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn org_owner_finish_refused_when_admin_not_mailed() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.org.bootstrap = false;
    cfg.help_email = Some("help@example.com".to_owned());
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    configure_security_email(&mut cfg, &stub)?;
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let (org, target) = seed_org_owner(&auth).await?;
    let token = browser_session(internal, "bob@example.com").await;
    let caller = session_caller(&auth, &token, "acme").await?;
    let admin = create_db_account(&auth, "carol", "carol@example.com").await?;
    run_cmd_clock(cfg.clone(), owner_cmd(org, target)?, &clock).await?;
    let act = owner_act(&auth, org).await?;
    add_org_person(
        &auth,
        OrgPersonJoin::builder()
            .tenant_id(org)
            .actor_account_id(account_id(&auth, "bob").await?)
            .target_account_id(admin)
            .username("carol")
            .name("Carol")
            .role(OrgRole::Admin)
            .caller(caller)
            .build(),
    )
    .await?;
    clock.advance(Duration::from_secs(7 * 86_400));
    let err = run_cmd_clock(cfg, finish_cmd(act, "ops", "elapsed"), &clock)
        .await
        .unwrap_err();
    assert!(format!("{err:#}").contains("not mailed"), "{err:#}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

fn delete_cmd(org: &str) -> Result<ServerCommand> {
    Ok(ServerCommand::try_parse_from([
        "lorebayd", "org", "delete", org, "--by", "ops", "--reason", REASON,
    ])?)
}

async fn seed_org_with_member(
    auth: &AuthState,
    internal: SocketAddr,
) -> Result<(Uuid, Uuid, Uuid)> {
    let alice = create_db_account(auth, "alice", "alice@example.com").await?;
    let bob = create_db_account(auth, "bob", "bob@example.com").await?;
    let created = create_org(
        auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Acme".to_owned(),
                TenantSlug::try_from("acme".to_owned())?,
            )?)
            .creator(bob)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    let org = Uuid::parse_str(&created.tenant.id)?;
    let token = browser_session(internal, "bob@example.com").await;
    let caller = session_caller(auth, &token, "acme").await?;
    add_org_person(
        auth,
        OrgPersonJoin::builder()
            .tenant_id(org)
            .actor_account_id(bob)
            .target_account_id(alice)
            .username("alice")
            .name("Alice")
            .role(OrgRole::Member)
            .caller(caller)
            .build(),
    )
    .await?;
    Ok((org, alice, bob))
}

async fn org_delete_act(auth: &AuthState, org: Uuid) -> Result<Uuid> {
    list_operator_acts(&auth.database)
        .await?
        .into_iter()
        .find(|act| act.command == "org_delete" && act.tenant_id == Some(org))
        .map(|act| act.id)
        .with_context(|| format!("missing delete act for {org}"))
}

async fn org_delete_cli(fixture: &Fixture, cfg: &ServerConfig, org: &str) -> Result<String> {
    let exe = ensure_example_built()?;
    let config = write_close_config(fixture, cfg)?;
    let mut command = AsyncCommand::new(exe);
    strip_ref_env(|key| {
        command.env_remove(key);
    });
    let output = command
        .arg("--config")
        .arg(config)
        .args(["org", "delete", org, "--by", "ops", "--reason", REASON])
        .output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "org delete failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}

fn configure_org_delete(cfg: &mut ServerConfig, stub: &MailStub, bootstrap: bool) -> Result<()> {
    cfg.org.bootstrap = bootstrap;
    cfg.help_email = Some("help@example.com".to_owned());
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    configure_security_email(cfg, stub)
}

#[tokio::test]
async fn org_delete_start_refuses_personal_namespace_and_configured_org() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    configure_org_delete(&mut cfg, &stub, true)?;
    let (serving, _, auth) = serve_auth(Server::builder(cfg.clone())).await?;
    let bootstrap_org = auth.org_tenant.get().context("missing bootstrap org")?;
    create_db_account(&auth, "bob", "bob@example.com").await?;
    let bootstrap_err = run_cmd(cfg.clone(), delete_cmd(bootstrap_org)?)
        .await
        .unwrap_err();
    assert!(
        format!("{bootstrap_err:#}").contains("configured organization"),
        "{bootstrap_err:#}"
    );
    let personal_err = run_cmd(cfg.clone(), delete_cmd("bob")?).await.unwrap_err();
    assert!(
        format!("{personal_err:#}").contains("deleted only with"),
        "{personal_err:#}"
    );
    assert!(list_operator_acts(&auth.database).await?.is_empty());
    assert!(stub.messages().is_empty());
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn org_delete_finish_refused_early_and_after_admin_sign_in() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    configure_org_delete(&mut cfg, &stub, false)?;
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let (org, _, _) = seed_org_with_member(&auth, internal).await?;
    let started = org_delete_cli(&fixture, &cfg, &org.to_string()).await?;
    assert!(
        started.contains(
            "preview spaces=0 goals=0 tasks=0 knowledge_entries=0 files=0 people=2 agents=0"
        ),
        "{started}"
    );
    assert!(started.contains("wait_started="), "{started}");
    let act = org_delete_act(&auth, org).await?;
    let mails = stub.wait_for_messages(2, Duration::from_secs(60)).await?;
    for address in ["alice@example.com", "bob@example.com"] {
        assert!(mails.iter().any(|mail| mail.to.as_deref() == Some(address)));
    }
    let early = run_cmd_clock(cfg.clone(), finish_cmd(act, "ops", "early"), &clock)
        .await
        .unwrap_err();
    assert!(format!("{early:#}").contains("wait"), "{early:#}");
    let _bob = browser_session(internal, "bob@example.com").await;
    let lag = SystemTime::now()
        .duration_since(clock.now())
        .unwrap_or_default();
    clock.advance(lag + Duration::from_secs(7 * 86_400 + 60));
    let used = run_cmd_clock(cfg.clone(), finish_cmd(act, "ops", "elapsed"), &clock)
        .await
        .unwrap_err();
    assert!(format!("{used:#}").contains("used"), "{used:#}");
    serving.abort();
    let _ = serving.await;
    let listed = run_act_list(&fixture, &cfg)?;
    for expected in [
        "waiting org_delete",
        "account=-",
        "by=ops",
        REASON,
        &format!("org={org}"),
    ] {
        assert!(listed.contains(expected), "{listed}");
    }
    assert!(!listed.contains("proofs="), "{listed}");
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn org_delete_finish_deletes_org_and_tells_members_naming_operator() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    configure_org_delete(&mut cfg, &stub, false)?;
    let clock = TestClock::new(SystemTime::now());
    let (serving, internal, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let (org, _, _) = seed_org_with_member(&auth, internal).await?;
    run_cmd_clock(cfg.clone(), delete_cmd(&org.to_string())?, &clock).await?;
    let act = org_delete_act(&auth, org).await?;
    let mails = stub.wait_for_messages(2, Duration::from_secs(60)).await?;
    for address in ["alice@example.com", "bob@example.com"] {
        let mail = mails
            .iter()
            .find(|mail| mail.to.as_deref() == Some(address))
            .with_context(|| format!("missing mail for {address}"))?;
        let text = mail.text.as_deref().context("missing mail text")?;
        assert!(text.contains("7 days") && text.contains(REASON), "{text}");
    }
    clock.advance(Duration::from_secs(7 * 86_400));
    run_cmd_clock(cfg.clone(), finish_cmd(act, "finisher", "elapsed"), &clock).await?;
    let bob_token = browser_session(internal, "bob@example.com").await;
    let missing = json_call(
        internal,
        ("GET", "/v1/namespaces/acme"),
        &bob_token,
        Value::Null,
        404,
    )
    .await;
    assert_eq!(missing["code"], "not_found.generic");
    let alice_token = browser_session(internal, "alice@example.com").await;
    for (slug, token) in [("bob", &bob_token), ("alice", &alice_token)] {
        let path = format!("/v1/namespaces/{slug}/inbox");
        let notice = wait_until("org deleted inbox notice", || async {
            let page = json_call(internal, ("GET", &path), token, Value::Null, 200).await;
            let hit = page["items"].as_array().into_iter().flatten().any(|item| {
                item["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("Acme was deleted by the server's operator"))
            });
            Ok(hit.then_some(()))
        })
        .await;
        notice?;
    }
    serving.abort();
    let _ = serving.await;
    let listed = run_act_list(&fixture, &cfg)?;
    assert!(
        listed.contains("finished org_delete") && listed.contains(&format!("org={org}")),
        "{listed}"
    );
    fixture.close().await;
    Ok(())
}

#[derive(Clone)]
struct RefuseOrgDelete {
    inner: Arc<Unlimited>,
    allow_blocked: Arc<AtomicBool>,
    preview_blocked: Arc<AtomicBool>,
}

impl RefuseOrgDelete {
    fn new(preview_blocked: Arc<AtomicBool>, allow_blocked: Arc<AtomicBool>) -> Self {
        Self {
            inner: Arc::new(Unlimited::new(AuditLog::Off)),
            allow_blocked,
            preview_blocked,
        }
    }
}

fn org_delete_refusal() -> Refusal {
    Refusal::builder()
        .kind(RefusalKind::Rule)
        .code("org.blocked")
        .sentence(verbatim("Org deletion blocked by host."))
        .build()
}

impl Entitlements for RefuseOrgDelete {
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        if ask.operation == WriteOperation::DeleteTenant
            && self.allow_blocked.load(Ordering::Relaxed)
        {
            return async { Ok(Allowance::Refused(org_delete_refusal())) }.boxed();
        }
        self.inner.allow(tx, ask)
    }
    fn audit_enabled<'a>(
        &'a self,
        conn: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        self.inner.audit_enabled(conn, tenant_id, at)
    }
    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[WriteOperation::DeleteTenant],
        }
    }
    fn limits<'a>(
        &'a self,
        conn: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        self.inner.limits(conn, subject)
    }
    fn preview<'a>(
        &'a self,
        conn: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        if ask.operation == WriteOperation::DeleteTenant
            && self.preview_blocked.load(Ordering::Relaxed)
        {
            return async {
                Ok(Preview {
                    refusal: Some(org_delete_refusal()),
                    ..Preview::default()
                })
            }
            .boxed();
        }
        self.inner.preview(conn, ask)
    }
    fn check_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        self.inner.check_store(tx, store)
    }
    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.inner.settle_store(tx, store_id, size, origin)
    }
    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        self.inner.free_bytes(tx, freed, origin)
    }
}

async fn run_cmd_with_entitlements(
    cfg: &ServerConfig,
    clock: &TestClock,
    double: &RefuseOrgDelete,
    cmd: ServerCommand,
) -> Result<()> {
    Box::pin(
        Server::builder(cfg.clone())
            .clock(Arc::new(clock.clone()))
            .entitlements(Arc::new(double.clone()))
            .command(cmd)
            .run(),
    )
    .await
}

#[tokio::test]
async fn org_delete_refused_where_entitlements_refuse_at_start_and_in_deleting_write() -> Result<()>
{
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    configure_org_delete(&mut cfg, &stub, false)?;
    let clock = TestClock::new(SystemTime::now());
    let preview_blocked = Arc::new(AtomicBool::new(true));
    let allow_blocked = Arc::new(AtomicBool::new(true));
    let double = RefuseOrgDelete::new(preview_blocked.clone(), allow_blocked.clone());
    let (serving, internal, auth) = serve_auth(
        Server::builder(cfg.clone())
            .clock(Arc::new(clock.clone()))
            .entitlements(Arc::new(double.clone())),
    )
    .await?;
    let (org, _, _) = seed_org_with_member(&auth, internal).await?;
    let start_err = run_cmd_with_entitlements(&cfg, &clock, &double, delete_cmd(&org.to_string())?)
        .await
        .unwrap_err();
    assert!(
        format!("{start_err:#}").contains("Org deletion blocked by host."),
        "{start_err:#}"
    );
    assert!(list_operator_acts(&auth.database).await?.is_empty());
    preview_blocked.store(false, Ordering::Relaxed);
    allow_blocked.store(false, Ordering::Relaxed);
    run_cmd_with_entitlements(&cfg, &clock, &double, delete_cmd(&org.to_string())?).await?;
    let act = org_delete_act(&auth, org).await?;
    clock.advance(Duration::from_secs(7 * 86_400));
    allow_blocked.store(true, Ordering::Relaxed);
    let finish_err =
        run_cmd_with_entitlements(&cfg, &clock, &double, finish_cmd(act, "ops", "elapsed"))
            .await
            .unwrap_err();
    assert!(
        format!("{finish_err:#}").contains("Org deletion blocked by host."),
        "{finish_err:#}"
    );
    let bob_token = browser_session(internal, "bob@example.com").await;
    let org_json = json_call(
        internal,
        ("GET", "/v1/namespaces/acme"),
        &bob_token,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(org_json["slug"], "acme");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn org_delete_finish_deletes_abandoned_org_with_no_recipients() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    configure_org_delete(&mut cfg, &stub, false)?;
    let clock = TestClock::new(SystemTime::now());
    let (serving, _, auth) =
        serve_auth(Server::builder(cfg.clone()).clock(Arc::new(clock.clone()))).await?;
    let bob = create_db_account(&auth, "bob", "bob@example.com").await?;
    let created = create_org(
        &auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Acme".to_owned(),
                TenantSlug::try_from("acme".to_owned())?,
            )?)
            .creator(bob)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    let org = Uuid::parse_str(&created.tenant.id)?;
    let close_act = start_close_act(&auth, bob, &clock).await?;
    clock.advance(Duration::from_secs(7 * 86_400));
    run_cmd_clock(cfg.clone(), finish_cmd(close_act, "ops", "close"), &clock).await?;
    wait_until("creator account removal", || async {
        let row = auth
            .database
            .connection()
            .query_one(&qeq("account", "id", "id", bob))
            .await?;
        Ok(row.is_none().then_some(()))
    })
    .await?;
    serving.abort();
    let _ = serving.await;

    run_cmd_clock(cfg.clone(), delete_cmd(&org.to_string())?, &clock).await?;
    let act = org_delete_act(&auth, org).await?;
    let waiting = run_act_list(&fixture, &cfg)?;
    let waiting_line = waiting
        .lines()
        .find(|line| line.contains(&act.to_string()))
        .context("missing org_delete act in act list")?;
    assert!(waiting_line.contains("wait_started="), "{waiting_line}");
    let early = run_cmd_clock(cfg.clone(), finish_cmd(act, "ops", "early"), &clock)
        .await
        .unwrap_err();
    assert!(format!("{early:#}").contains("wait"), "{early:#}");

    clock.advance(Duration::from_secs(7 * 86_400));
    run_cmd_clock(cfg.clone(), finish_cmd(act, "finisher", "elapsed"), &clock).await?;
    let listed = run_act_list(&fixture, &cfg)?;
    assert!(
        listed.contains("finished org_delete") && listed.contains(&format!("org={org}")),
        "{listed}"
    );
    fixture.close().await;
    Ok(())
}
