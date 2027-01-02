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
use crate::helpers::{
    Fixture, browser_session, consent_oauth_code, exchange_oauth_code, join_space_agent, json_call,
    register_oauth_client,
};
use crate::listeners::{configure, serve};
use crate::notifications::{agent_in_space, capture_auth, tool};

const OLD: [&str; 4] = [
    "Privatetitle",
    "Privatebody",
    "Privateheadline",
    "Privatechoice",
];
const OLD_GOAL: [&str; 8] = [
    "Privategoaltitle",
    "Privategoaloutcome",
    "Privatecheckwording",
    "Privateroundheadline",
    "Privateverifiedtext",
    "Privateoptionlabel",
    "Privateupdateheadline",
    "Privatestoppedreason",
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

#[tokio::test]
async fn operator_erase_goal_round_update_and_request_fields() -> Result<()> {
    Box::pin(run_goal_erase_test()).await
}

async fn run_goal_erase_test() -> Result<()> {
    let t = Box::pin(Test::new(&["alice", "bob"], None)).await?;
    let seeded = Box::pin(seed_goal_fields(&t)).await?;
    Box::pin(assert_control_approval_erase(
        &t,
        &seeded.agent,
        &seeded.space,
    ))
    .await?;
    Box::pin(assert_historical_proposal_gate_erase(
        &t,
        &seeded.agent,
        &seeded.space,
    ))
    .await?;
    Box::pin(assert_approved_goal_change_draft_copy_refused(
        &t,
        &seeded.agent,
    ))
    .await?;
    let export = Box::pin(start_export(&t)).await?;
    Box::pin(t.archive()).await?;
    let refused = Box::pin(run_cmd(
        t.cfg.clone(),
        command(&seeded.change_req_id, "prompt", None)?,
    ))
    .await
    .unwrap_err();
    assert!(
        format!("{refused:#}").contains("cannot erase")
            || format!("{refused:#}").contains("prompt"),
        "{refused:#}"
    );
    Box::pin(assert_goal_change_check_erase(&t, &seeded.change_req_id)).await?;
    let erasures = [
        (&seeded.goal_id, "outcome", &seeded.goal_id),
        (&seeded.goal_link, "title", &seeded.goal_id),
        (&seeded.goal_id, "checks.1.wording", &seeded.goal_id),
        (&seeded.round_id, "headline", &seeded.round_id),
        (&seeded.update_id, "headline", &seeded.update_id),
        (&seeded.update_id, "stopped", &seeded.update_id),
        (&seeded.update_id, "verified.1.text", &seeded.update_id),
        (
            &seeded.question_req_id,
            "options.1.label",
            &seeded.question_req_id,
        ),
    ];
    for (target, field, confirm) in erasures {
        Box::pin(t.cli(target, field, Some(confirm)))
            .await
            .with_context(|| format!("erase {field} on {target}"))?;
    }
    Box::pin(assert_goal_erase_reads(&t, &seeded)).await?;
    Box::pin(assert_export_refused(&t, &export)).await;
    let fresh = Box::pin(start_export(&t)).await?;
    Box::pin(assert_goal_export_content(&t, &fresh, &seeded.goal_id)).await?;
    Box::pin(t.close()).await;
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

struct SeededGoal {
    agent: String,
    space: String,
    goal_id: String,
    goal_link: String,
    round_id: String,
    update_id: String,
    change_req_id: String,
    achievement_req_id: String,
    question_req_id: String,
}

async fn seed_goal_fields(t: &Test) -> Result<SeededGoal> {
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    let (goal_id, goal_link, check_id) = create_seed_goal(t).await?;
    let task = tool(
        t.public,
        &agent,
        "start_task",
        json!({"space_id": space, "goal_id": goal_id, "title": "Goal task"}),
    )
    .await?;
    let task_id = task["task_id"].as_str().context("task id")?.to_owned();
    let (round_id, update_id) = Box::pin(seed_goal_work(
        t,
        &agent,
        (&space, &goal_id),
        (&check_id, &task_id),
    ))
    .await?;
    let (change_req_id, achievement_req_id, question_req_id) = goal_request_ids(t).await?;
    wait_until("update feed card", || async {
        let feed = t
            .api(
                ("GET", "/v1/namespaces/team/feed?space=team"),
                Value::Null,
                200,
            )
            .await;
        Ok(serde_json::to_string(&feed)?
            .contains(OLD_GOAL[6])
            .then_some(()))
    })
    .await?;
    Ok(SeededGoal {
        agent,
        space,
        goal_id,
        goal_link,
        round_id,
        update_id,
        change_req_id,
        achievement_req_id,
        question_req_id,
    })
}

async fn create_seed_goal(t: &Test) -> Result<(String, String, String)> {
    let goal = t
        .api(
            ("POST", "/v1/namespaces/team/spaces/team/goals"),
            json!({
                "title": OLD_GOAL[0],
                "outcome": OLD_GOAL[1],
                "checks": [{"wording": OLD_GOAL[2]}],
                "due": "2099-12-31",
            }),
            201,
        )
        .await;
    let goal_id = goal["id"].as_str().context("goal id")?.to_owned();
    let goal_link = goal["short_link"]
        .as_str()
        .context("goal short_link")?
        .to_owned();
    let check_id = goal["terms"]["checks"][0]["id"]
        .as_str()
        .context("check id")?
        .to_owned();
    t.api(
        (
            "PATCH",
            &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}"),
        ),
        json!({"version": 1, "outcome": OLD_GOAL[1]}),
        200,
    )
    .await;
    Ok((goal_id, goal_link, check_id))
}

async fn seed_goal_work(
    t: &Test,
    agent: &str,
    (space, goal_id): (&str, &str),
    (check_id, task_id): (&str, &str),
) -> Result<(String, String)> {
    tool(t.public, agent, "pursue_goal", json!({"goal_id": goal_id})).await?;
    tool(
        t.public,
        agent,
        "add_finding",
        json!({"goal_id": goal_id, "check_id": check_id, "verdict": "pass", "evidence": "https://ci.example.com/runs/1"}),
    )
    .await?;
    tool(
        t.public,
        agent,
        "propose_goal_change",
        json!({
            "goal_id": goal_id,
            "version": 2,
            "title": "Updated focus",
            "checks": [{"check": "C-1", "wording": {"parts": [{"inferred": "Privateproposedcheckwording"}]}}],
            "rationale": "Sharpen goal",
        }),
    )
    .await?;
    let round = tool(
        t.public,
        agent,
        "add_round",
        json!({"goal_id": goal_id, "headline": OLD_GOAL[3]}),
    )
    .await?;
    let update = tool(
        t.public,
        agent,
        "add_goal_update",
        json!({
            "goal_id": goal_id,
            "headline": OLD_GOAL[6],
            "health": "on_track",
            "stopped": OLD_GOAL[7],
            "verified": [{"check": check_id, "text": OLD_GOAL[4]}],
        }),
    )
    .await?;
    tool(
        t.public,
        agent,
        "ask_question",
        json!({
            "space_id": space,
            "task_id": task_id,
            "question": "Which option?",
            "options": [{"label": OLD_GOAL[5]}, {"label": "Fallback option"}],
        }),
    )
    .await?;
    Ok((
        round["id"].as_str().context("round id")?.to_owned(),
        update["id"].as_str().context("update id")?.to_owned(),
    ))
}

async fn goal_request_ids(t: &Test) -> Result<(String, String, String)> {
    let list = t
        .api(
            ("GET", "/v1/namespaces/team/spaces/team/requests"),
            Value::Null,
            200,
        )
        .await;
    let items = list["items"].as_array().context("request items")?;
    let find_req = |kind: &str| {
        items
            .iter()
            .find(|r| r["kind"] == kind)
            .and_then(|r| r["id"].as_str())
            .map(ToOwned::to_owned)
    };
    Ok((
        find_req("proposal").context("goal_change request")?,
        find_req("achievement").context("achievement request")?,
        find_req("question").context("question request")?,
    ))
}

async fn assert_goal_erase_reads(t: &Test, seeded: &SeededGoal) -> Result<()> {
    Box::pin(assert_goal_terms_reads(t, &seeded.goal_id)).await?;
    for path in [
        format!(
            "/v1/namespaces/team/spaces/team/goals/{}/outline",
            seeded.goal_id
        ),
        format!(
            "/v1/namespaces/team/spaces/team/goals/{}/history",
            seeded.goal_id
        ),
    ] {
        let body = t.api(("GET", &path), Value::Null, 200).await;
        let text = serde_json::to_string(&body)?;
        assert!(
            text.contains("Erased by the server's operator")
                && !text.contains(OLD_GOAL[3])
                && !text.contains(OLD_GOAL[6]),
            "{path}: {text}"
        );
    }
    let outline = t
        .api(
            (
                "GET",
                &format!(
                    "/v1/namespaces/team/spaces/team/goals/{}/outline?text=true&chapter=1",
                    seeded.goal_id
                ),
            ),
            Value::Null,
            200,
        )
        .await;
    let outline_text = outline["text"].as_str().context("outline text")?;
    assert!(
        outline_text.contains("Erased by the server's operator")
            && !outline_text.contains(OLD_GOAL[3])
            && !outline_text.contains(OLD_GOAL[4])
            && !outline_text.contains(OLD_GOAL[6]),
        "{outline_text}"
    );
    let feed = t
        .api(
            ("GET", "/v1/namespaces/team/feed?space=team"),
            Value::Null,
            200,
        )
        .await;
    let feed_text = serde_json::to_string(&feed)?;
    assert!(
        feed_text.contains("Erased by the server's operator") && !feed_text.contains(OLD_GOAL[6]),
        "{feed_text}"
    );
    Box::pin(assert_goal_request_reads(t, seeded)).await
}

async fn assert_goal_terms_reads(t: &Test, goal_id: &str) -> Result<()> {
    for suffix in ["", "?v=1"] {
        let goal = t
            .api(
                (
                    "GET",
                    &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}{suffix}"),
                ),
                Value::Null,
                200,
            )
            .await;
        let text = serde_json::to_string(&goal)?;
        assert!(
            text.contains("Erased by the server's operator")
                && goal["terms"]["outcome"]["parts"][0]["inferred"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Erased by the server's operator")),
            "goal{suffix}: {text}"
        );
        for old in [OLD_GOAL[0], OLD_GOAL[1], OLD_GOAL[2]] {
            assert!(!text.contains(old), "goal{suffix} still has {old}: {text}");
        }
    }
    let goal = t
        .api(
            (
                "GET",
                &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}"),
            ),
            Value::Null,
            200,
        )
        .await;
    let released = serde_json::to_string(&goal["released"])?;
    assert!(
        released.contains("Erased by the server's operator") && !released.contains(OLD_GOAL[7]),
        "released: {released}"
    );
    Ok(())
}

async fn assert_goal_request_reads(t: &Test, seeded: &SeededGoal) -> Result<()> {
    let checks = [
        (&seeded.change_req_id, OLD_GOAL[0], "goal_change"),
        (
            &seeded.change_req_id,
            "Privateproposedcheckwording",
            "goal_change check",
        ),
        (&seeded.achievement_req_id, OLD_GOAL[2], "achievement"),
        (&seeded.question_req_id, OLD_GOAL[5], "question"),
    ];
    for (req_id, old, kind) in checks {
        let req = t
            .api(
                (
                    "GET",
                    &format!("/v1/namespaces/team/spaces/team/requests/{req_id}"),
                ),
                Value::Null,
                200,
            )
            .await;
        let text = serde_json::to_string(&req)?;
        assert!(
            text.contains("Erased by the server's operator") && !text.contains(old),
            "{kind}: {text}"
        );
        if kind == "question" {
            assert_eq!(req["words_removed"], json!(true), "{kind}: {req}");
        } else {
            assert!(req.get("words_removed").is_none(), "{kind}: {req}");
        }
    }
    let search = t
        .api(
            (
                "GET",
                &format!(
                    "/v1/namespaces/team/spaces/team/requests?keyword={}",
                    OLD_GOAL[0]
                ),
            ),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(search["items"], json!([]), "{search}");
    Ok(())
}

async fn assert_goal_export_content(t: &Test, export: &str, goal_id: &str) -> Result<()> {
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
        let mut content = String::new();
        entry.read_to_string(&mut content)?;
        if entry.name()?.ends_with(".json") {
            let _: Value = serde_json::from_str(&content)?;
        }
        text.push_str(&content);
    }
    assert!(text.contains(goal_id) && text.contains("Erased by the server's operator"));
    for old in OLD_GOAL {
        assert!(!text.contains(old), "{text}");
    }
    Ok(())
}

async fn assert_control_approval_erase(t: &Test, agent: &str, space: &str) -> Result<()> {
    let space_req = tool(
        t.public,
        agent,
        "ask_approval",
        json!({
            "space_id": space,
            "operation": "change_space",
            "arguments": {"about": "Privatespaceabout"},
        }),
    )
    .await?;
    let space_req_id = space_req["request"]["id"]
        .as_str()
        .context("space approval id")?
        .to_owned();
    let token_req = tool(
        t.public,
        agent,
        "ask_approval",
        json!({
            "operation": "create_token",
            "arguments": {"name": "private-secret-script", "space": "team", "can": "read", "expires": "30d"},
        }),
    )
    .await?;
    let token_req_id = token_req["request"]["id"]
        .as_str()
        .context("token approval id")?
        .to_owned();
    for (id, field) in [
        (&space_req_id, "values.1.value"),
        (&token_req_id, "details.1.value"),
    ] {
        let err = Box::pin(run_cmd(t.cfg.clone(), command(id, field, None)?))
            .await
            .unwrap_err();
        assert!(format!("{err:#}").contains("pending"), "{err:#}");
    }
    let pending = t
        .api(
            (
                "GET",
                &format!("/v1/namespaces/team/spaces/team/requests/{space_req_id}"),
            ),
            Value::Null,
            200,
        )
        .await;
    assert!(
        serde_json::to_string(&pending)?.contains("Privatespaceabout"),
        "{pending}"
    );
    decline_and_erase_control(t, &space_req_id, &token_req_id).await
}

async fn assert_goal_change_check_erase(t: &Test, change_req_id: &str) -> Result<()> {
    let copied = Box::pin(run_cmd(
        t.cfg.clone(),
        command(change_req_id, "versions.1.draft.outcome", None)?,
    ))
    .await
    .unwrap_err();
    assert!(format!("{copied:#}").contains("copy"), "{copied:#}");
    Box::pin(t.cli(
        change_req_id,
        "versions.1.draft.checks.1.wording",
        Some(change_req_id),
    ))
    .await?;
    let text = assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{change_req_id}"),
        "Privateproposedcheckwording",
    )
    .await?;
    assert!(text.contains("C-1"), "{text}");
    Ok(())
}

async fn create_approved_goal_change(
    t: &Test,
    agent: &str,
    title: &str,
    mut change_args: serde_json::Map<String, Value>,
) -> Result<(String, String)> {
    let goal = t
        .api(
            ("POST", "/v1/namespaces/team/spaces/team/goals"),
            json!({
                "title": title,
                "outcome": "Base outcome",
                "checks": [{"wording": "Base check"}],
                "due": "2099-12-31",
            }),
            201,
        )
        .await;
    let goal_id = goal["id"].as_str().context("goal id")?.to_owned();
    change_args.insert("goal_id".into(), json!(goal_id));
    change_args.insert("version".into(), json!(1));
    tool(
        t.public,
        agent,
        "propose_goal_change",
        Value::Object(change_args),
    )
    .await?;
    let list = t
        .api(
            ("GET", "/v1/namespaces/team/spaces/team/requests"),
            Value::Null,
            200,
        )
        .await;
    let change_req_id = list["items"]
        .as_array()
        .context("request items")?
        .iter()
        .find(|r| r["kind"] == "proposal" && r["target"]["id"] == goal_id)
        .and_then(|r| r["id"].as_str())
        .context("approved goal_change request")?
        .to_owned();
    t.api(
        (
            "POST",
            &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}/approve"),
        ),
        json!({"request": change_req_id, "version": 1}),
        200,
    )
    .await;
    Ok((goal_id, change_req_id))
}

async fn assert_approved_goal_change_draft_copy_refused(t: &Test, agent: &str) -> Result<()> {
    let args = serde_json::from_value(json!({
        "title": "Approved secret title",
        "rationale": "Change title",
    }))?;
    let (goal_id, change_req_id) =
        create_approved_goal_change(t, agent, "Approved change base", args).await?;
    let err = Box::pin(run_cmd(
        t.cfg.clone(),
        command(&change_req_id, "versions.1.draft.title", None)?,
    ))
    .await
    .unwrap_err();
    assert!(format!("{err:#}").contains("goal"), "{err:#}");
    Box::pin(t.cli(&goal_id, "title", Some(&goal_id))).await?;
    assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{change_req_id}"),
        "Approved secret title",
    )
    .await?;
    let read = t
        .api(
            (
                "GET",
                &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}"),
            ),
            Value::Null,
            200,
        )
        .await;
    assert!(
        read["title"]
            .as_str()
            .is_some_and(|s| s.starts_with("Erased by the server's operator")),
        "{read}"
    );
    assert_approved_drop_change_copy_refused(t, agent).await
}

async fn assert_approved_drop_change_copy_refused(t: &Test, agent: &str) -> Result<()> {
    let args = serde_json::from_value(json!({
        "drop": "Approved secret drop reason",
        "rationale": "Drop goal",
    }))?;
    let (goal_id, drop_req_id) =
        create_approved_goal_change(t, agent, "Approved drop base", args).await?;
    let err = Box::pin(run_cmd(
        t.cfg.clone(),
        command(&drop_req_id, "versions.1.drop_reason", None)?,
    ))
    .await
    .unwrap_err();
    assert!(format!("{err:#}").contains("goal"), "{err:#}");
    Box::pin(t.cli(&goal_id, "drop_reason", Some(&goal_id))).await?;
    assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{drop_req_id}"),
        "Approved secret drop reason",
    )
    .await?;
    Ok(())
}

async fn assert_erased_request(t: &Test, path: &str, absent: &str) -> Result<String> {
    let body = t.api(("GET", path), Value::Null, 200).await;
    let text = serde_json::to_string(&body)?;
    assert!(
        text.contains("Erased by the server's operator") && !text.contains(absent),
        "{path}: {text}"
    );
    Ok(text)
}

async fn decline_and_erase_control(t: &Test, space_req_id: &str, token_req_id: &str) -> Result<()> {
    for path in [
        format!("/v1/namespaces/team/spaces/team/requests/{space_req_id}/decline"),
        format!("/v1/namespaces/team/requests/{token_req_id}/decline"),
    ] {
        t.api(("POST", &path), json!({"reason": "Not now"}), 200)
            .await;
    }
    let space_out = Box::pin(t.cli(space_req_id, "values.1.value", Some(space_req_id))).await?;
    let token_out = Box::pin(t.cli(token_req_id, "details.1.value", Some(token_req_id))).await?;
    assert!(
        space_out.contains("done") && token_out.contains("done"),
        "{space_out}\n{token_out}"
    );
    let token_preview = Box::pin(t.cli(token_req_id, "details.1.value", None)).await?;
    assert!(token_preview.contains("previous_act="), "{token_preview}");
    assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{space_req_id}"),
        "Privatespaceabout",
    )
    .await?;
    let token_req = t
        .api(
            (
                "GET",
                &format!("/v1/namespaces/team/requests/{token_req_id}"),
            ),
            Value::Null,
            200,
        )
        .await;
    let token_req_text = serde_json::to_string(&token_req)?;
    assert!(
        !token_req_text.contains("private-secret-script")
            && token_req_text.contains("A change only the people it concerns can see"),
        "{token_req_text}"
    );
    for keyword in ["Privatespaceabout", "private-secret-script"] {
        let search = t
            .api(
                (
                    "GET",
                    &format!("/v1/namespaces/team/spaces/team/requests?keyword={keyword}"),
                ),
                Value::Null,
                200,
            )
            .await;
        assert_eq!(search["items"], json!([]), "{keyword}: {search}");
    }
    Ok(())
}

async fn alice_member_id(t: &Test) -> Result<String> {
    let members = t
        .api(
            ("GET", "/v1/namespaces/team/spaces/team/members"),
            Value::Null,
            200,
        )
        .await;
    Ok(members["items"][0]["person"]["id"]
        .as_str()
        .context("alice member id")?
        .to_owned())
}

async fn propose_gate_goal(t: &Test, agent: &str, space: &str) -> Result<(String, String)> {
    let alice_id = alice_member_id(t).await?;
    let proposed = tool(
        t.public,
        agent,
        "propose_goal",
        json!({
            "space_id": space,
            "title": "Gate shift goal",
            "outcome": {"parts": [{"inferred": "Outcome for gates"}]},
            "checks": [
                {"wording": {"parts": [{"inferred": "Gate goal check"}]}},
                {
                    "wording": {"parts": [{"inferred": "Target latency"}]},
                    "kind": "target",
                    "target": {
                        "name": "API: p99 latency",
                        "unit": "ms",
                        "direction": "at_most",
                        "baseline": 100,
                        "target": 50,
                    },
                },
            ],
            "due": "2099-12-31",
            "gates": [
                {"wording": {"parts": [{"inferred": "Privatefirstgate"}]}, "person": alice_id},
                {"wording": {"parts": [{"inferred": "Privatesecondgate"}]}, "person": alice_id},
            ],
        }),
    )
    .await?;
    let goal_id = proposed["id"]
        .as_str()
        .context("proposed goal id")?
        .to_owned();
    let list = t
        .api(
            ("GET", "/v1/namespaces/team/spaces/team/requests"),
            Value::Null,
            200,
        )
        .await;
    let proposal_req_id = list["items"]
        .as_array()
        .context("request items")?
        .iter()
        .find(|r| r["kind"] == "proposal" && r["target"]["id"] == goal_id)
        .and_then(|r| r["id"].as_str())
        .context("goal proposal request")?
        .to_owned();
    Ok((goal_id, proposal_req_id))
}

async fn assert_historical_proposal_gate_erase(t: &Test, agent: &str, space: &str) -> Result<()> {
    let (goal_id, proposal_req_id) = propose_gate_goal(t, agent, space).await?;
    assert_proposal_draft_copy_refused(t, &proposal_req_id).await?;
    let approved = t
        .api(
            (
                "POST",
                &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}/approve"),
            ),
            json!({"version": 1}),
            200,
        )
        .await;
    let approval = tool(
        t.public,
        agent,
        "ask_approval",
        json!({"space_id": space, "goal_id": goal_id, "gate": "2", "action": "Ship gate 2"}),
    )
    .await?;
    let approval_req_id = approval["id"]
        .as_str()
        .context("approval request id")?
        .to_owned();
    let after_remove = t
        .api(
            (
                "PATCH",
                &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}/gates"),
            ),
            json!({"remove": "1"}),
            200,
        )
        .await;
    let version = after_remove["terms"]["version"]
        .as_i64()
        .unwrap_or(approved["terms"]["version"].as_i64().unwrap_or(1) + 1);
    Box::pin(t.cli(&goal_id, "gates.1.wording", Some(&goal_id))).await?;
    Box::pin(t.cli(&goal_id, "checks.2.target_name", Some(&goal_id))).await?;
    let text = assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{proposal_req_id}"),
        "Privatesecondgate",
    )
    .await?;
    assert!(
        text.contains("Privatefirstgate") && !text.contains("p99 latency"),
        "{text}"
    );
    assert_proposal_title_erased_via_goal(t, &goal_id, &proposal_req_id).await?;
    assert_approval_gate_kept_pending(t, &goal_id, &approval_req_id, version).await
}

async fn assert_proposal_draft_copy_refused(t: &Test, proposal_req_id: &str) -> Result<()> {
    let copied = Box::pin(run_cmd(
        t.cfg.clone(),
        command(proposal_req_id, "versions.1.draft.title", None)?,
    ))
    .await
    .unwrap_err();
    assert!(format!("{copied:#}").contains("copy"), "{copied:#}");
    Ok(())
}

async fn assert_proposal_title_erased_via_goal(
    t: &Test,
    goal_id: &str,
    proposal_req_id: &str,
) -> Result<()> {
    Box::pin(t.cli(goal_id, "title", Some(goal_id))).await?;
    assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{proposal_req_id}"),
        "Gate shift goal",
    )
    .await?;
    Ok(())
}

async fn assert_approval_gate_kept_pending(
    t: &Test,
    goal_id: &str,
    approval_req_id: &str,
    version: i64,
) -> Result<()> {
    assert_erased_request(
        t,
        &format!("/v1/namespaces/team/spaces/team/requests/{approval_req_id}"),
        "Privatesecondgate",
    )
    .await?;
    t.api(
        (
            "PATCH",
            &format!("/v1/namespaces/team/spaces/team/goals/{goal_id}"),
        ),
        json!({"version": version, "outcome": "Updated outcome"}),
        200,
    )
    .await;
    let approval_after = t
        .api(
            (
                "GET",
                &format!("/v1/namespaces/team/spaces/team/requests/{approval_req_id}"),
            ),
            Value::Null,
            200,
        )
        .await;
    assert_eq!(approval_after["status"], "pending", "{approval_after}");
    Ok(())
}

#[tokio::test]
async fn operator_erase_question_prompt_removes_read_decisions() -> Result<()> {
    let t = Test::new(&["alice", "bob"], None).await?;
    let (agent, space) = agent_in_space((t.public, t.internal), &t.alice, "Team").await?;
    t.api(
        ("POST", "/v1/namespaces/team/spaces/team/members"),
        json!({"person": "bob", "role": "admin"}),
        201,
    )
    .await;
    let shared = shared_channel_token(&t, &space).await;
    let asked = tool(
        t.public,
        &agent,
        "ask_question",
        json!({
            "space_id": space,
            "question": "Private prompt wording?",
            "options": [{"label": "Coast"}, {"label": "Inland"}],
        }),
    )
    .await?;
    let req_id = asked["id"].as_str().context("request id")?;
    let detail_path = format!("/v1/namespaces/team/spaces/team/requests/{req_id}");
    assert_open_question_before_erasure(&t, &detail_path).await?;
    let before_concealed_web = json_call(
        t.public,
        ("GET", &format!("/api{detail_path}")),
        &shared,
        Value::Null,
        200,
    )
    .await;
    let mut before_concealed_mcp = tool(
        t.public,
        &shared,
        "get_request",
        json!({"request_id": req_id}),
    )
    .await?;
    if let Some(obj) = before_concealed_mcp.as_object_mut() {
        obj.remove("arrived");
    }

    t.cli(req_id, "prompt", Some(req_id)).await?;

    assert_erased_open_question_reads(
        &t,
        req_id,
        &detail_path,
        &shared,
        (&before_concealed_web, &before_concealed_mcp),
    )
    .await?;
    t.close().await;
    Ok(())
}

async fn shared_channel_token(t: &Test, space: &str) -> String {
    let prompt = t
        .api(
            (
                "GET",
                "/v1/namespaces/team/spaces/team/join-prompt?tool=other",
            ),
            Value::Null,
            200,
        )
        .await;
    let client = register_oauth_client(t.public, "Shared bot").await;
    let code = consent_oauth_code(
        t.internal,
        &t.alice,
        &client,
        prompt["mcp_address"].as_str().unwrap(),
        true,
    )
    .await;
    let token = exchange_oauth_code(t.public, &client, &code).await;
    join_space_agent(
        t.public,
        &token,
        space,
        ("Shared bot", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    token
}

async fn assert_open_question_before_erasure(t: &Test, detail_path: &str) -> Result<()> {
    let before = t.api(("GET", detail_path), Value::Null, 200).await;
    let ops: Vec<&str> = before["decisions"]
        .as_array()
        .context("before decisions")?
        .iter()
        .filter_map(|d| d["operation"].as_str())
        .collect();
    assert!(
        ops.contains(&"answer_request")
            && ops.contains(&"hand_off_request")
            && ops.contains(&"reassign_request"),
        "{before}"
    );
    assert!(
        before["deciders"]
            .as_array()
            .is_some_and(|list| list.iter().any(|p| p["name"] == "bob")),
        "{before}"
    );
    assert!(before.get("words_removed").is_none(), "{before}");
    Ok(())
}

async fn assert_erased_open_question_reads(
    t: &Test,
    req_id: &str,
    detail_path: &str,
    shared: &str,
    (before_concealed_web, before_concealed_mcp): (&Value, &Value),
) -> Result<()> {
    let after = t.api(("GET", detail_path), Value::Null, 200).await;
    assert_eq!(after["words_removed"], json!(true), "{after}");
    assert_eq!(after["state"], "open", "{after}");
    assert!(
        after["words"]["question"]
            .as_str()
            .is_some_and(|s| s.starts_with("Erased by the server's operator")),
        "{after}"
    );
    assert_eq!(after["decisions"], json!([]), "{after}");
    assert!(after.get("deciders").is_none(), "{after}");

    let list = t
        .api(
            ("GET", "/v1/namespaces/team/spaces/team/requests"),
            Value::Null,
            200,
        )
        .await;
    let listed = list["items"]
        .as_array()
        .context("list items")?
        .iter()
        .find(|item| item["id"] == req_id)
        .context("listed erased question")?;
    assert_eq!(listed["words_removed"], json!(true), "{listed}");
    assert_eq!(listed["state"], "open", "{listed}");
    assert_eq!(listed["decisions"], json!([]), "{listed}");
    assert!(listed.get("deciders").is_none(), "{listed}");

    let after_concealed_web = json_call(
        t.public,
        ("GET", &format!("/api{detail_path}")),
        shared,
        Value::Null,
        200,
    )
    .await;
    let mut after_concealed_mcp = tool(
        t.public,
        shared,
        "get_request",
        json!({"request_id": req_id}),
    )
    .await?;
    if let Some(obj) = after_concealed_mcp.as_object_mut() {
        obj.remove("arrived");
    }
    assert_eq!(&after_concealed_web, before_concealed_web);
    assert_eq!(&after_concealed_mcp, before_concealed_mcp);
    assert_eq!(
        after_concealed_web.as_object().map(serde_json::Map::len),
        Some(2)
    );
    assert!(after_concealed_web.get("words_removed").is_none());
    assert!(after_concealed_web.get("asker").is_none());
    Ok(())
}
