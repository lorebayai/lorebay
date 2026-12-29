use std::fs;
use std::net::SocketAddr;
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Duration as ChronoDuration, FixedOffset, Utc};
use lorebay_auth::{
    AuthState, FinishExportInput, NewOrg, RecordExportInput, account_purge_functions, create_org,
    delete_org_tenant, finish_export, read_account_export_in, record_export,
};
use lorebay_core::{ActorChannel, EventLog, EventWake, TenantDetails, TenantSlug};
use lorebay_database::{Database, begin_read};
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
use sea_orm::sea_query::{Alias, Expr, ExprTrait, InsertStatement, Query, UpdateStatement};
use sea_orm::{ConnectionTrait, DbErr, Value as SeaValue};
use serde_json::{Map, Value, json};
use uuid::Uuid;

use crate::helpers::reference_host::ensure_example_built;
use crate::helpers::{Fixture, browser_session, json_call, users_file_builder, write_users_file};
use crate::listeners::configure;
use crate::notifications::{
    col, configure_security_email, give_address, qeq, serve_auth, wait_for,
};

const REASON: &str = "data request ticket 42";
const CLI_HASH: &str = "cli-refresh-hash-must-not-export";
const AGENT_HASH: &str = "agent-refresh-hash-must-not-export";
const SESSION_HASH: &str = "session-refresh-hash-must-not-export";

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

    serving.abort();
    let _ = serving.await;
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
    let notice = wait_for(|| async {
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
    let output = Command::new(exe)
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
    journal_and_drop_account_erasure(&cfg, &auth.database, account).await?;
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
    let parts = ErasureParts::from([(
        "auth.account_deletion".into(),
        json!((account, Uuid::now_v7())),
    )]);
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
