use std::io::{Cursor, Read};
use std::net::SocketAddr;

use anyhow::{Context, Result, ensure};
use lorebay_auth::{
    AuthState, EraseOperatorRecordInput, NewOrg, OrgPersonJoin, OrgRole, add_org_person,
    change_account_stop, create_org, erase_operator_record, finish_record_erase_notice,
    operator_act_recipients,
};
use lorebay_core::{
    ActorChannel, TaskTarget, TenantDetails, TenantSlug, delete_task, resolve_operator_record,
};
use lorebay_jobs::ProcessRole;
use lorebay_server::{Server, ServerCommand, ServerConfig};
use lorebay_testkit::MailStub;
use reqwest::Client;
use serde_json::{Value, json};
use tokio::process::Command;
use tokio::task::JoinHandle;
use uuid::Uuid;
use zip::ZipArchive;

use super::message::configure_message;
use super::{
    REASON, create_db_account, run_cmd, session_caller, strip_ref_env, wait_until,
    write_close_config,
};
use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::reference_host::ensure_example_built;
use crate::helpers::{Fixture, browser_session, json_call};
use crate::listeners::{configure, serve};
use crate::notifications::{agent_in_space, capture_auth, tool};

const OLD: [&str; 4] = [
    "Privatetitle",
    "Privatebody",
    "Privateheadline",
    "Privatechoice",
];

struct Test {
    fixture: Fixture,
    cfg: ServerConfig,
    auth: AuthState,
    public: SocketAddr,
    internal: SocketAddr,
    alice: String,
    serving: JoinHandle<Result<()>>,
}

impl Test {
    async fn new(users: &[&str], stub: Option<&MailStub>) -> Result<Self> {
        ensure_example_built()?;
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        let mut cfg = fixture.config.clone();
        cfg.audit = true;
        cfg.org.bootstrap = false;
        cfg.bases.web = Some("http://localhost:8080".into());
        cfg.sign_in.fresh_for = Some("15m".into());
        cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
        if let Some(stub) = stub {
            configure_message(&mut cfg, stub.base_url()?)?;
        }
        let (builder, recv) = capture_auth(Server::builder(cfg.clone()));
        let (serving, (public, internal, _)) = serve(builder).await;
        let auth = recv.recv()?;
        let alice = seed_people(&auth, internal, users).await?;
        Ok(Self {
            fixture,
            cfg,
            auth,
            public: public.unwrap(),
            internal,
            alice,
            serving,
        })
    }

    async fn api(&self, call: (&str, &str), body: Value, status: u16) -> Value {
        json_call(self.internal, call, &self.alice, body, status).await
    }

    async fn archive(&self) -> Result<()> {
        let path = "/v1/namespaces/team/spaces/team/archive";
        let preview = self
            .api(("POST", path), json!({"confirm": false}), 422)
            .await;
        let confirmation = preview["confirmation"]
            .as_str()
            .context("archive confirmation")?;
        self.api(
            ("POST", path),
            json!({"confirm": true, "confirmation": confirmation}),
            200,
        )
        .await;
        Ok(())
    }

    async fn cli(&self, target: &str, field: &str, confirm: Option<&str>) -> Result<String> {
        let mut args = vec![
            "record", "erase", target, "--field", field, "--by", "ops", "--reason", REASON,
        ];
        if let Some(id) = confirm {
            args.extend(["--confirm", id]);
        }
        self.run(&args).await
    }

    async fn run(&self, args: &[&str]) -> Result<String> {
        let config = write_close_config(&self.fixture, &self.cfg)?;
        let mut cmd = Command::new(ensure_example_built()?);
        strip_ref_env(|key| {
            cmd.env_remove(key);
        });
        let output = cmd.arg("--config").arg(config).args(args).output().await?;
        ensure!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8(output.stdout)?)
    }

    async fn close(self) {
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}

async fn seed_people(auth: &AuthState, internal: SocketAddr, users: &[&str]) -> Result<String> {
    let alice = create_db_account(auth, "alice", "alice@example.com").await?;
    let created = create_org(
        auth,
        NewOrg::builder()
            .details(TenantDetails::new(
                "Our organization".into(),
                TenantSlug::try_from("team".to_owned())?,
            )?)
            .creator(alice)
            .channel(ActorChannel::Web)
            .build(),
    )
    .await?;
    let tenant: Uuid = created.tenant.id.parse()?;
    let cookie = browser_session(internal, "alice@example.com").await;
    for name in users.iter().copied().filter(|name| *name != "alice") {
        let account = create_db_account(auth, name, &format!("{name}@example.com")).await?;
        let caller = session_caller(auth, &cookie, "team").await?;
        add_org_person(
            auth,
            OrgPersonJoin::builder()
                .tenant_id(tenant)
                .actor_account_id(alice)
                .target_account_id(account)
                .username(name)
                .name(name)
                .role(OrgRole::Member)
                .caller(caller)
                .build(),
        )
        .await?;
    }
    Ok(cookie)
}

#[tokio::test]
async fn operator_erase_task_field_leaves_reads_search_and_exports() -> Result<()> {
    let t = Test::new(&["alice", "bob"], None).await?;
    let (id, fields) = seed_fields(&t).await?;
    let path = format!("/v1/namespaces/team/spaces/team/tasks/{id}");
    let before = t.api(("GET", &path), Value::Null, 200).await;
    let export = start_export(&t).await?;
    t.archive().await?;
    let preview = t.cli(&id, "title", None).await?;
    assert!(
        preview.contains(&format!("record={id}")) && preview.contains("older backup"),
        "{preview}"
    );
    let wrong = run_cmd(
        t.cfg.clone(),
        command(&id, "title", Some(&Uuid::now_v7().to_string()))?,
    )
    .await
    .unwrap_err();
    assert!(format!("{wrong:#}").contains("--confirm"));
    for (record, field) in fields {
        t.cli(&record, field, Some(&record)).await?;
    }
    let repeated = t.cli(&id, "title", Some(&id)).await?;
    assert!(
        repeated.contains(" done") && !repeated.contains(" resumed"),
        "{repeated}"
    );
    assert_reads(&t, &path, &before).await?;
    assert_export_refused(&t, &export).await;
    let fresh = start_export(&t).await?;
    assert_export_content(&t, &fresh, &id).await?;
    let audit = t
        .api(
            ("GET", "/v1/namespaces/team/audit-events"),
            Value::Null,
            200,
        )
        .await;
    assert!(
        audit["items"]
            .as_array()
            .context("audit")?
            .iter()
            .any(|a| a["actor"]["kind"] == "operator" && a["actor"]["reason"] == REASON),
        "{audit}"
    );
    assert_deleted_task_audit(&t, &id, &before).await?;
    t.close().await;
    Ok(())
}

async fn assert_deleted_task_audit(t: &Test, id: &str, before: &Value) -> Result<()> {
    t.api(
        ("POST", "/v1/namespaces/team/spaces/team/restore"),
        Value::Null,
        200,
    )
    .await;
    let caller = session_caller(&t.auth, &t.alice, "team").await?;
    t.auth
        .library
        .run_write(async |w| {
            delete_task(
                w,
                &caller,
                TaskTarget {
                    path_space: Some("team"),
                    task_id: id,
                },
            )
            .await
        })
        .await?;
    let audit = t
        .api(
            ("GET", "/v1/namespaces/team/audit-events"),
            Value::Null,
            200,
        )
        .await;
    let erased = audit["items"]
        .as_array()
        .context("audit")?
        .iter()
        .find(|a| a["kind"] == "record.field_erased")
        .context("record.field_erased audit event")?;
    assert_eq!(erased["target"]["key"], before["key"], "{erased}");
    assert_eq!(
        erased["target"]["short_link"], before["short_link"],
        "{erased}"
    );
    Ok(())
}

async fn seed_fields(t: &Test) -> Result<(String, Vec<(String, &'static str)>)> {
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    t.api(
        ("POST", "/v1/namespaces/team/spaces/team/members"),
        json!({"person":"bob","role":"admin"}),
        201,
    )
    .await;
    let task = tool(
        t.public,
        &agent,
        "start_task",
        json!({"space_id":space,"title":OLD[0]}),
    )
    .await?;
    let id = task["task_id"].as_str().context("task ID")?.to_owned();
    let path = format!("/v1/namespaces/team/spaces/team/tasks/{id}");
    let cp = json_call(
        t.public,
        ("POST", &format!("/api{path}/checkpoints")),
        &agent,
        json!({"headline":"Step complete","body":OLD[1]}),
        201,
    )
    .await;
    tool(
        t.public,
        &agent,
        "finish_task",
        json!({"task_id":id,"state":"done",
        "result":{"headline":OLD[2],"decisions":[{"choice":OLD[3]}]},"review":true}),
    )
    .await?;
    let outline = t
        .api(("GET", &format!("{path}/outline")), Value::Null, 200)
        .await;
    let result = outline["objects"]
        .as_array()
        .context("outline objects")?
        .iter()
        .find(|o| o["kind"] == "result")
        .context("result object")?["id"]
        .as_str()
        .context("result ID")?
        .to_owned();
    let checkpoint = cp["checkpoint"]["id"]
        .as_str()
        .context("checkpoint")?
        .to_owned();
    Ok((
        id.clone(),
        vec![
            (id, "title"),
            (checkpoint, "body"),
            (result.clone(), "headline"),
            (result, "decisions.1.choice"),
        ],
    ))
}

async fn assert_reads(t: &Test, path: &str, before: &Value) -> Result<()> {
    let read = t.api(("GET", path), Value::Null, 200).await;
    assert!(
        read["title"]
            .as_str()
            .context("title")?
            .starts_with("Erased by the server's operator")
    );
    for field in [
        "task_id",
        "key",
        "state",
        "agent_id",
        "agent_name",
        "person_id",
        "person",
        "review",
        "review_revision",
    ] {
        assert_eq!(read[field], before[field], "{field}");
    }
    let outline = t
        .api(("GET", &format!("{path}/outline")), Value::Null, 200)
        .await;
    let request = before["review_request"]["id"]
        .as_str()
        .context("review request")?;
    let requests = t
        .api(
            ("GET", &format!("/v1/namespaces/team/requests/{request}")),
            Value::Null,
            200,
        )
        .await;
    assert!(
        requests
            .to_string()
            .contains("Erased by the server's operator"),
        "{requests}"
    );
    let text = format!("{outline}{requests}");
    for old in OLD {
        assert!(!text.contains(old), "{text}");
    }
    assert_searches(t).await
}

async fn assert_searches(t: &Test) -> Result<()> {
    let names = t
        .api(
            ("GET", "/v1/namespaces/team/search?q=Privatetitle"),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(names["groups"], json!([]), "{names}");
    for old in OLD {
        let search = t
            .api(
                (
                    "GET",
                    &format!("/v1/namespaces/team/spaces/team/tasks?keyword={old}"),
                ),
                Value::Null,
                200,
            )
            .await;
        assert!(
            search["items"]
                .as_array()
                .context("task search items")?
                .is_empty(),
            "{search}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn operator_erase_notifies_owners_and_writer_once() -> Result<()> {
    let stub = MailStub::start().await?;
    let t = Test::new(&["alice", "bob", "carol"], Some(&stub)).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    let task = tool(
        t.public,
        &agent,
        "start_task",
        json!({"space_id":space,"title":"Privatewords"}),
    )
    .await?;
    let id = task["task_id"].as_str().context("task")?;
    let carol = prepare_recipients(&t).await?;
    let pending = seed_prior_erases(&t, id).await?;
    let output = t.cli(id, "title", Some(id)).await?;
    assert!(
        output.contains(&format!("act={pending} resumed")),
        "{output}"
    );
    let mails = stub.messages();
    let mails: Vec<_> = mails
        .iter()
        .filter(|m| m.text.as_deref().is_some_and(|s| s.contains("erased text")))
        .collect();
    let mut recipients: Vec<_> = mails.iter().filter_map(|m| m.to.as_deref()).collect();
    recipients.sort_unstable();
    assert_eq!(
        recipients,
        ["alice@example.com", "bob@example.com", "carol@example.com"]
    );
    for mail in &mails {
        let text = mail.text.as_deref().context("mail text")?;
        assert!(text.contains(REASON) && !text.contains("Privatewords") && !text.contains("Team"));
        let html = mail.html.as_deref().context("mail HTML")?;
        assert!(
            !html.contains("/t/")
                && !html.contains("/spaces/")
                && html.contains("href=\"http://localhost:8080/\"")
        );
    }
    let acts = t
        .run(&["act", "list", "--by", "ops", "--reason", "audit check"])
        .await?;
    assert!(
        acts.contains("record_erase") && acts.contains("field=title"),
        "{acts}"
    );
    assert_inboxes(&t, carol).await?;
    t.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_erase_resumes_pending_notices_after_target_deletion() -> Result<()> {
    let stub = MailStub::start().await?;
    let t = Test::new(&["alice", "bob"], Some(&stub)).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    resume_deleted_checkpoint(&t, &agent, &space).await?;
    resume_deleted_space(&t, &agent, &space).await?;
    let mails: Vec<_> = stub
        .messages()
        .into_iter()
        .filter(|m| m.text.as_deref().is_some_and(|s| s.contains("erased text")))
        .collect();
    assert_eq!(mails.len(), 2, "{mails:?}");
    t.close().await;
    Ok(())
}

async fn resume_deleted_checkpoint(t: &Test, agent: &str, space: &str) -> Result<()> {
    let task = tool(
        t.public,
        agent,
        "start_task",
        json!({"space_id":space,"title":"Secret words"}),
    )
    .await?;
    let id = task["task_id"].as_str().context("task")?;
    let cp = json_call(
        t.public,
        (
            "POST",
            &format!("/api/v1/namespaces/team/spaces/team/tasks/{id}/checkpoints"),
        ),
        agent,
        json!({"headline":"Step","body":"Secret checkpoint body"}),
        201,
    )
    .await;
    let cp_id = cp["checkpoint"]["id"].as_str().context("checkpoint")?;
    seed_pending_erase(t, cp_id, "body").await?;
    let caller = session_caller(&t.auth, &t.alice, "team").await?;
    t.auth
        .library
        .run_write(async |w| {
            delete_task(
                w,
                &caller,
                TaskTarget {
                    path_space: Some("team"),
                    task_id: id,
                },
            )
            .await
        })
        .await?;
    let cp_preview = t.cli(cp_id, "body", None).await?;
    assert!(cp_preview.contains("previous_act="), "{cp_preview}");
    let cp_resumed = t.cli(cp_id, "body", Some(cp_id)).await?;
    assert!(cp_resumed.contains("resumed"), "{cp_resumed}");
    Ok(())
}

async fn resume_deleted_space(t: &Test, agent: &str, space: &str) -> Result<()> {
    let task = tool(
        t.public,
        agent,
        "start_task",
        json!({"space_id":space,"title":"Space delete words"}),
    )
    .await?;
    let id = task["task_id"].as_str().context("task2")?;
    seed_pending_erase(t, id, "title").await?;
    t.archive().await?;
    t.api(
        ("DELETE", "/v1/namespaces/team/spaces/team"),
        json!({"confirm":true,"name":"Team"}),
        200,
    )
    .await;
    let resumed = t.cli(id, "title", Some(id)).await?;
    assert!(resumed.contains("resumed"), "{resumed}");
    Ok(())
}

async fn seed_pending_erase(t: &Test, target: &str, field: &str) -> Result<()> {
    let record = resolve_operator_record(t.auth.database.connection(), target).await?;
    erase_operator_record(
        &t.auth.database,
        &t.auth.library,
        EraseOperatorRecordInput::builder()
            .record(record)
            .field(field)
            .by_name("ops")
            .reason(REASON)
            .now(t.auth.clock.now())
            .build(),
    )
    .await?;
    Ok(())
}

async fn seed_prior_erases(t: &Test, id: &str) -> Result<Uuid> {
    let record = resolve_operator_record(t.auth.database.connection(), id).await?;
    let mut pending = None;
    for reason in [REASON, "Superseding erasure"] {
        let act = erase_operator_record(
            &t.auth.database,
            &t.auth.library,
            EraseOperatorRecordInput::builder()
                .record(record.clone())
                .field("title")
                .by_name("ops")
                .reason(reason)
                .now(t.auth.clock.now())
                .build(),
        )
        .await?;
        if reason == REASON {
            pending = Some(act.id);
            continue;
        }
        for (_, account, _) in operator_act_recipients(&t.auth.database, &[act.id]).await? {
            finish_record_erase_notice(
                &t.auth.database,
                &t.auth.library,
                (act.id, account),
                t.auth.clock.now(),
            )
            .await?;
        }
    }
    pending.context("unfinished erase")
}

async fn prepare_recipients(t: &Test) -> Result<Uuid> {
    let mut accounts = Vec::new();
    for name in ["alice", "bob", "carol"] {
        let cookie = browser_session(t.internal, &format!("{name}@example.com")).await;
        let caller = session_caller(&t.auth, &cookie, "team").await?;
        let account: Uuid = caller.account_id.context("account")?.parse()?;
        accounts.push(account);
        if name != "alice" {
            t.api(
                ("POST", "/v1/namespaces/team/spaces/team/members"),
                json!({"person":name,"role":"owner"}),
                201,
            )
            .await;
        }
        if name == "bob" {
            t.api(
                (
                    "PATCH",
                    &format!("/v1/namespaces/team/people/{}", caller.person_id),
                ),
                json!({"role":"admin"}),
                200,
            )
            .await;
        }
    }
    let alice_id = session_caller(&t.auth, &t.alice, "team").await?.person_id;
    let bob = browser_session(t.internal, "bob@example.com").await;
    json_call(
        t.internal,
        ("PATCH", "/v1/namespaces/team/spaces/team/members/alice"),
        &bob,
        json!({"role":"contributor"}),
        200,
    )
    .await;
    remove_person_confirmed(t.internal, &alice_id, &bob).await;
    t.auth
        .library
        .run_write(async |w| change_account_stop(w, accounts[2], true).await)
        .await?;
    Ok(accounts[2])
}

async fn remove_person_confirmed(internal: SocketAddr, person_id: &str, session: &str) {
    let removal_path = format!("/v1/namespaces/team/people/{person_id}");
    let preview = json_call(
        internal,
        ("DELETE", &removal_path),
        session,
        json!({"confirm":false}),
        422,
    )
    .await;
    let confirmation = preview["confirmation"].as_str().unwrap();
    json_call(
        internal,
        ("DELETE", &removal_path),
        session,
        json!({"confirm":true, "confirmation":confirmation}),
        200,
    )
    .await;
}

async fn assert_inboxes(t: &Test, carol: Uuid) -> Result<()> {
    t.auth
        .library
        .run_write(async |w| change_account_stop(w, carol, false).await)
        .await?;
    for (name, namespace) in [("alice", "alice"), ("bob", "team"), ("carol", "team")] {
        let cookie = browser_session(t.internal, &format!("{name}@example.com")).await;
        let path = format!("/v1/namespaces/{namespace}/inbox");
        let inbox = wait_until("erase notice", || async {
            let page = json_call(t.internal, ("GET", &path), &cookie, Value::Null, 200).await;
            let notices: Vec<_> = page["items"]
                .as_array()
                .context("inbox items")?
                .iter()
                .filter(|i| i["text"].as_str().is_some_and(|s| s.contains(REASON)))
                .cloned()
                .collect();
            Ok((!notices.is_empty()).then_some(notices))
        })
        .await?;
        assert_eq!(inbox.len(), 1, "{name}: {inbox:?}");
        assert!(!serde_json::to_string(&inbox)?.contains("Privatewords"));
    }
    Ok(())
}

fn command(target: &str, field: &str, confirm: Option<&str>) -> Result<ServerCommand> {
    let mut args = vec![
        "lorebayd", "record", "erase", target, "--field", field, "--by", "ops", "--reason", REASON,
    ];
    if let Some(id) = confirm {
        args.extend(["--confirm", id]);
    }
    Ok(ServerCommand::try_parse_from(args)?)
}

async fn start_export(t: &Test) -> Result<String> {
    let headers = format!(
        "Content-Type: application/json\r\nIdempotency-Key: {}\r\n",
        Uuid::now_v7()
    );
    let response = mounted_request(
        t.internal,
        (
            "POST",
            "/v1/namespaces/team/exports",
            Some(&t.alice),
            &headers,
            "{\"space\":\"team\"}",
        ),
    )
    .await;
    let id = mounted_body(&response, 201)["id"]
        .as_str()
        .context("export ID")?
        .to_owned();
    wait_until("ready export", || async {
        let export = t
            .api(
                ("GET", &format!("/v1/namespaces/team/exports/{id}")),
                Value::Null,
                200,
            )
            .await;
        ensure!(
            export["state"] == "running" || export["state"] == "ready",
            "export did not complete: {export}"
        );
        Ok((export["state"] == "ready").then_some(()))
    })
    .await?;
    Ok(id)
}

async fn assert_export_refused(t: &Test, id: &str) {
    let response = mounted_request(
        t.internal,
        (
            "GET",
            &format!("/v1/namespaces/team/exports/{id}/content"),
            Some(&t.alice),
            "",
            "",
        ),
    )
    .await;
    assert_eq!(mounted_body(&response, 409)["code"], "export.voided");
}

async fn assert_export_content(t: &Test, export: &str, task: &str) -> Result<()> {
    let response = Client::builder()
        .no_proxy()
        .build()?
        .get(format!(
            "http://{}/v1/namespaces/team/exports/{export}/content",
            t.internal
        ))
        .bearer_auth(&t.alice)
        .send()
        .await?
        .error_for_status()?;
    let mut zip = ZipArchive::new(Cursor::new(response.bytes().await?))?;
    let mut text = String::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        entry.read_to_string(&mut text)?;
    }
    assert!(text.contains(task) && text.contains("Erased by the server's operator"));
    for old in OLD {
        assert!(!text.contains(old), "{text}");
    }
    Ok(())
}
