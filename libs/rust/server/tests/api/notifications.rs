use std::array::from_fn;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use axum::Router;
use axum::extract::{FromRef, FromRequestParts};
use axum::http::Request;
use chrono::{DateTime, TimeDelta, Utc};
use jiff::tz::TimeZone;
use lorebay_auth::{
    AccountInbound, AuthState, NewOrg, OrgPersonJoin, OrgRole, OutsideAccount, SignUpMode,
    TenantDeletionError, VerifiedCaller, add_org_person, change_account_stop, create_org,
    delete_org_tenant,
};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, AllowAll, Caller, CallerPolicy, Event, LibrarySettings,
    NotificationObjectKind, NotificationReadCandidate, NotificationReadDecision, TenantDetails,
    TenantError, TenantSlug, active_tenant_links_in, read_decisions_in, read_notifications_in,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::{ListenerKind, TargetNamespace};
use lorebay_jobs::ProcessRole;
use lorebay_notifications::{
    Action, DeliveryIntent, DeliveryState, DigestFrequency, DigestSetting, EmailRule,
    EmailSettings, Fields, HostKind, InboxQuery, KindGroup, NotificationClass, NotificationType,
    NotifierAdapter, QuietDays, RenderContext, RenderedText, TypeHandler, UpdateKind,
    list_deliveries, list_inbox, notification_instances, set_digest_setting,
};
use lorebay_server::{AppState, Server, ServerBuilder, ServerConfig};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
    purge_functions as storage_purge_functions,
};
use lorebay_testkit::MailStub;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, OnConflict, Query, SelectStatement, SimpleExpr};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbErr, QueryResult, TryGetable,
};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::{
    ConfigurableReadPolicy, Fixture, browser_session, join_space_agent, json_call, mcp_tool_call,
    oauth_agent_connection, users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};

const POLL: Duration = Duration::from_millis(25);
const BUDGET: Duration = Duration::from_secs(15);

macro_rules! db_insert {
    {$tx:expr, $table:literal $(, conflict $pk:literal)?; $($col:literal => $val:expr),+ $(,)?} => {{
        let mut q = Query::insert();
        q.into_table(Alias::new($table)).columns([$($col),+].map(Alias::new))
            .values_panic(Vec::<SimpleExpr>::from([$($val.into()),+]));
        $(q.on_conflict(OnConflict::column(Alias::new($pk)).do_nothing().to_owned());)?
        $tx.execute(&q).await?
    }};
}

#[derive(Debug)]
struct HostMilestoneHandler;

impl TypeHandler for HostMilestoneHandler {
    fn fields(&self, e: &Event) -> Option<Fields> {
        Some(Fields(BTreeMap::from([
            ("tenant_id".into(), json!(e.tenant_id?)),
            ("milestone".into(), json!("alpha")),
        ])))
    }

    fn render(&self, fields: &Fields, _: &RenderContext) -> Option<RenderedText> {
        let m = fields.0.get("milestone")?.as_str()?;
        let r = RenderedText::builder()
            .subject(format!("Milestone {m}"))
            .lines(vec![format!("Reached {m}.").into()])
            .action(None::<Action>);
        Some(r.build())
    }
}

#[derive(Clone)]
struct PrevEmail(Uuid, i64, i64, String, DateTime<Utc>);

fn milestone_type() -> NotificationType {
    NotificationType::builder()
        .key("acme.milestone")
        .class(NotificationClass::Activity { category: None })
        .update_kind(Some(UpdateKind::Host(HostKind {
            key: "acme.milestone".into(),
            label: "Milestones".into(),
            group: KindGroup::Goals,
        })))
        .email(EmailRule::Never)
        .moments(BTreeMap::from([("acme.milestone_reached".into(), vec![1])]))
        .handler(Arc::new(HostMilestoneHandler))
        .build()
}

#[tokio::test]
async fn host_notification_type_fills_the_inbox() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    let b = users_file_builder(cfg).notification_types(vec![milestone_type()]);
    let (serving, internal, auth) = serve_auth(b).await?;
    let org = Uuid::parse_str(auth.org_tenant.get().context("missing org")?)?;
    let _alice = browser_session(internal, "alice").await;
    let conn = auth.database.connection();
    let aq = qeq("account_person", "account_id,person_id", "tenant_id", org);
    let row = conn
        .query_one(&aq)
        .await?
        .context("missing account_person")?;
    let (account, person): (Uuid, Uuid) = (col(&row, 0)?, col(&row, 1)?);
    let ev_meta = ("acme.milestone_reached", "HostMilestone", org);
    append_ev(&auth, ev_meta, None, vec![person]).await?;
    let q = InboxQuery::builder()
        .account_id(account)
        .tenant_id(org)
        .limit(20_u64)
        .build();
    let update = wait_for(|| async {
        Ok(list_inbox(conn, &q)
            .await?
            .into_iter()
            .find(|u| u.type_key == "acme.milestone"))
    })
    .await?;
    assert_eq!(update.kind.as_deref(), Some("acme.milestone"));
    assert!(list_deliveries(conn, account).await?.is_empty());
    verify_core_notification_read_rules(&auth, org, person).await?;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn org_deleted_notice_keeps_its_names() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    cfg.users_file = Some(users);
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg)).await?;
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let owner = second_org(&auth, &alice, &bob).await?;
    delete_org_tenant(&auth, Some(&owner), &owner.tenant_id).await?;

    // A repeated deletion answers not found only once the org's rows are gone.
    wait_for(|| async {
        match delete_org_tenant(&auth, None, &owner.tenant_id).await {
            Ok(()) => Ok(None),
            Err(TenantDeletionError::Tenant(TenantError::NotFound)) => Ok(Some(())),
            Err(error) => Err(error.into()),
        }
    })
    .await?;
    wait_for(|| async {
        let inbox = ("GET", "/v1/namespaces/bob/inbox");
        let page = json_call(internal, inbox, &bob, Value::Null, 200).await;
        let line = "Cartography was deleted by alice";
        Ok(page.to_string().contains(line).then_some(()))
    })
    .await?;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn demotion_to_viewer_tells_person_and_goal_receiver() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    let names = ["alice", "bob", "carol"];
    cfg.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &names,
    ));
    let (serving, internal, _auth) = serve_auth(users_file_builder(cfg)).await?;
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let carol = browser_session(internal, "carol").await;
    let space = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", space),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let members = "/v1/namespaces/team/spaces/team/members";
    for (name, role) in [("bob", "admin"), ("carol", "contributor")] {
        let added = json!({"person":name,"role":role});
        json_call(internal, ("POST", members), &alice, added, 201).await;
    }
    let goals = "/v1/namespaces/team/spaces/team/goals";
    let checks = json!([{"wording":"The plan is out"}]);
    let goal = json!({"title":"Launch","outcome":"Shipped","checks":checks,"due":"2099-01-01"});
    json_call(internal, ("POST", goals), &carol, goal, 201).await;

    let viewer = json!({"role":"viewer","confirm":true});
    let demoted = format!("{members}/carol");
    json_call(internal, ("PATCH", &demoted), &bob, viewer, 200).await;

    let inbox = ("GET", "/v1/namespaces/team/inbox");
    wait_for(|| async {
        let told = json_call(internal, inbox, &carol, Value::Null, 200).await;
        let received = json_call(internal, inbox, &alice, Value::Null, 200).await;
        let both = told
            .to_string()
            .contains("You were made a Viewer of Team by bob")
            && received
                .to_string()
                .contains("carol became a Viewer of Team: G-1 passed to you");
        Ok(both.then_some(()))
    })
    .await?;
    let actor = json_call(internal, inbox, &bob, Value::Null, 200).await;
    ensure!(!actor.to_string().contains("Viewer"), "{actor}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn proposal_decisions_tell_proposer_by_entry_title() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    cfg.users_file = Some(users);
    let (serving, internal, _auth) = serve_auth(users_file_builder(cfg)).await?;
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    propose_as_contributor(internal, (&alice, &bob), ["Shipping", "Refunds"]).await?;
    let space = "/v1/namespaces/team/spaces/team/knowledge";
    let listed = format!("{space}/proposals");
    let waiting = json_call(internal, ("GET", &listed), &alice, Value::Null, 200).await;
    for request in waiting["items"].as_array().context("no proposals")? {
        let proposal = &request["proposals"][0];
        let id = proposal["id"].as_str().context("no proposal ID")?;
        let hash = &proposal["change"]["hash"];
        let (verb, body) = match proposal["entry"]["path"].as_str() {
            Some("Shipping") => ("approve", json!({"hash":hash})),
            _ => ("decline", json!({"hash":hash,"text":"Needs sources"})),
        };
        let decide = format!("{listed}/{id}/{verb}");
        json_call(internal, ("POST", &decide), &alice, body, 200).await;
    }

    let inbox = ("GET", "/v1/namespaces/team/inbox");
    let declined = wait_for(|| async {
        let news = json_call(internal, inbox, &bob, Value::Null, 200).await;
        let items = news["items"].as_array().cloned().unwrap_or_default();
        let told = |words: &str| items.iter().find(|item| item["text"] == words).cloned();
        let approved = told("alice approved your change to Shipping · Team");
        let declined = told("alice declined your change to Refunds: \"Needs sources\" · Team");
        Ok(approved.and(declined))
    })
    .await?;
    let update = format!("{}/{}", inbox.1, declined["id"].as_str().context("no ID")?);
    let opened = json_call(internal, ("GET", &update), &bob, Value::Null, 200).await;
    ensure!(opened["records"][0]["kind"] == "request", "{opened}");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

const ERASED_NOTICE: &str = "A notice about a proposed change was erased · Team";

/// Each proposer has one target of their three proposals' notices erased.
const ERASED_PROPOSERS: [(&str, ProposalPart); 3] = [
    ("bob", ProposalPart::Proposal),
    ("carol", ProposalPart::Request),
    ("dan", ProposalPart::Entry),
];

#[derive(Clone, Copy)]
enum ProposalPart {
    Entry,
    Proposal,
    Request,
}

#[tokio::test]
async fn inbox_says_nothing_of_an_erased_proposal() -> Result<()> {
    let erased = ErasedNotices::new().await?;
    let inbox = "/v1/namespaces/team/inbox";

    for (person, session) in &erased.proposers {
        let news = json_call(erased.internal, ("GET", inbox), session, Value::Null, 200).await;
        let items = news["items"].as_array().context("no items")?;
        let notices: Vec<_> = items
            .iter()
            .filter(|item| item["kind"] == "knowledge")
            .collect();
        ensure!(notices.len() == 3, "{person}: {news}");
        for item in notices {
            let update = format!("{inbox}/{}", item["id"].as_str().context("no ID")?);
            let opened =
                json_call(erased.internal, ("GET", &update), session, Value::Null, 200).await;
            for read in [item, &opened] {
                ensure!(read["text"] == ERASED_NOTICE, "{person}: {read}");
                let named = ["record_id", "record_key", "record_title", "action"];
                ensure!(
                    named.iter().all(|field| read[field] == Value::Null),
                    "{person}: {read}"
                );
            }
            ensure!(opened["records"] == json!([]), "{person}: {opened}");
        }
    }

    erased.close().await;
    Ok(())
}

/// A server where each proposer was told of an approved, a declined and an out-of-date
/// proposal, and one part of each was erased since.
struct ErasedNotices {
    fixture: Fixture,
    serving: JoinHandle<Result<()>>,
    internal: SocketAddr,
    proposers: Vec<(&'static str, String)>,
}

impl ErasedNotices {
    async fn new() -> Result<Self> {
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        fixture.config.release.insert("short_links".into(), false);
        let names = ["alice", "bob", "carol", "dan"];
        let users = write_users_file(fixture.directory.path(), "users.json", &names);
        fixture.config.users_file = Some(users);
        let (serving, internal, auth) =
            serve_auth(users_file_builder(fixture.config.clone())).await?;
        let alice = browser_session(internal, "alice").await;
        let spaces = ("POST", "/v1/namespaces/team/spaces");
        json_call(internal, spaces, &alice, json!({"name":"Team"}), 201).await;
        let mut proposers = Vec::new();
        for (person, part) in ERASED_PROPOSERS {
            let session = browser_session(internal, person).await;
            let ids = tell_of_three_proposals(internal, &alice, (person, &session), part).await?;
            for id in ids {
                erase_record(&auth, id).await?;
            }
            proposers.push((person, session));
        }
        Ok(Self {
            fixture,
            serving,
            internal,
            proposers,
        })
    }

    async fn close(self) {
        self.serving.abort();
        let _ = self.serving.await;
        self.fixture.close().await;
    }
}

/// Has the person propose a new entry that is approved, one that is declined and a change
/// that goes out of date; returns the ID of the given part of each, once they're told.
async fn tell_of_three_proposals(
    internal: SocketAddr,
    alice: &str,
    (person, session): (&str, &str),
    part: ProposalPart,
) -> Result<Vec<Uuid>> {
    let space = "/v1/namespaces/team/spaces/team";
    let members = format!("{space}/members");
    let added = json!({"person":person,"role":"contributor"});
    json_call(internal, ("POST", &members), alice, added, 201).await;
    let entries = format!("{space}/knowledge");
    let entry = |path: String| json!({"path":path,"name":path,"summary":"How","content":"Body"});
    let stale = entry(format!("Stale-{person}"));
    let stale = json_call(internal, ("POST", &entries), alice, stale, 201).await;
    let stale = format!("{entries}/{}", stale["key"].as_str().context("no key")?);
    for path in [format!("New-{person}"), format!("Refused-{person}")] {
        json_call(internal, ("POST", &entries), session, entry(path), 201).await;
    }
    let change = json!({"version":1,"content":"Theirs"});
    json_call(internal, ("PATCH", &stale), session, change, 201).await;

    let listed = format!("{entries}/proposals");
    let waiting = json_call(internal, ("GET", &listed), alice, Value::Null, 200).await;
    let mut ids = Vec::new();
    for request in waiting["items"].as_array().context("no proposals")? {
        let proposal = &request["proposals"][0];
        // An earlier proposer's erased proposal may be listed without its path.
        let path = proposal["entry"]["path"].as_str().unwrap_or_default();
        if !path.ends_with(person) {
            continue;
        }
        let id = match part {
            ProposalPart::Proposal => &proposal["id"],
            ProposalPart::Request => &request["request"]["id"],
            ProposalPart::Entry => &proposal["entry"]["id"],
        };
        ids.push(id.as_str().context("no ID")?.parse()?);
        let verb = match path.split('-').next() {
            Some("New") => ("approve", json!({"hash":proposal["change"]["hash"]})),
            Some("Refused") => (
                "decline",
                json!({"hash":proposal["change"]["hash"],"text":"Needs sources"}),
            ),
            _ => continue,
        };
        let decide = format!(
            "{listed}/{}/{}",
            proposal["id"].as_str().context("no ID")?,
            verb.0
        );
        json_call(internal, ("POST", &decide), alice, verb.1, 200).await;
    }
    ensure!(ids.len() == 3, "{waiting}");
    let change = json!({"version":1,"content":"Ours"});
    json_call(internal, ("PATCH", &stale), alice, change, 200).await;

    let inbox = ("GET", "/v1/namespaces/team/inbox");
    wait_for(|| async {
        let news = json_call(internal, inbox, session, Value::Null, 200).await;
        let text = news.to_string();
        let told = ["New-", "Refused-", "Stale-"]
            .iter()
            .all(|name| text.contains(&format!("{name}{person}")));
        Ok(told.then_some(()))
    })
    .await?;
    Ok(ids)
}

async fn erase_record(auth: &AuthState, id: Uuid) -> Result<()> {
    tombstone_record(auth, id, ErasureCause::Erasure).await
}

async fn tombstone_record(auth: &AuthState, id: Uuid, cause: ErasureCause) -> Result<()> {
    let registry = ErasureRegistry::new(storage_purge_functions(), Vec::new())?;
    let erasure = Erasure::builder()
        .scope(Scope::builder().kind(ScopeKind::Record).id(id).build())
        .tenant_id(None)
        .space_id(None)
        .cause(cause)
        .class(PurgeClass::Hour)
        .build();
    auth.database
        .write(async |tx| {
            erase(tx, &registry, &[erasure], &ErasureParts::new())
                .await
                .map_err(|error| DbErr::Custom(error.to_string()))
        })
        .await?;
    Ok(())
}

async fn namespace_id(internal: SocketAddr, token: &str, slug: &str) -> Result<String> {
    let path = format!("/v1/namespaces/{slug}");
    json_call(internal, ("GET", &path), token, Value::Null, 200).await["id"]
        .as_str()
        .context("missing namespace ID")
        .map(str::to_owned)
}

async fn wait_for_digest(stub: &MailStub, heading: &str) -> Result<String> {
    wait_for(|| async {
        let digest = stub.messages().into_iter().filter_map(|mail| mail.text);
        Ok(digest.into_iter().find(|text| text.contains(heading)))
    })
    .await
}

#[tokio::test]
async fn digest_lists_requests_waiting_on_recipient_with_blocking_first() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    configure_security_email(&mut fixture.config, &stub)?;
    configure_digest_email(&mut fixture.config);
    fixture.config.release.insert("short_links".into(), false);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    let (builder, received) = capture_auth(users_file_builder(fixture.config.clone()));
    let (serving, (public, internal, _)) = serve(builder).await;
    let (public, auth) = (public.context("no public listener")?, received.recv()?);
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let team_id = namespace_id(internal, &alice, "team").await?;
    let path = "/v1/namespaces/team/people";
    let people = json_call(internal, ("GET", path), &alice, Value::Null, 200).await;
    let [alice_id, bob_id] = ["alice", "bob"].map(|name| {
        let items = people["items"].as_array().into_iter().flatten();
        let found = items.into_iter().find(|person| person["username"] == name);
        found.map_or(Value::Null, |person| person["id"].clone())
    });

    let (agent, space) = agent_in_space((public, internal), &alice, "Team").await?;
    ask_and_deliver(public, &agent, (&space, &alice_id)).await?;
    let inbox = ("GET", "/v1/namespaces/team/inbox");
    wait_for(|| async {
        let news = json_call(internal, inbox, &alice, Value::Null, 200).await;
        Ok(news
            .to_string()
            .contains("delivered a result")
            .then_some(()))
    })
    .await?;
    let (other, private) = agent_in_space((public, internal), &bob, "Private").await?;
    let question = json!({"space_id":private,"to":bob_id,"question":"Acquire Globex?"});
    tool(public, &other, "ask_question", question).await?;
    send_digests_to(&auth, "alice", (8, Duration::from_secs(1))).await?;

    let mail = wait_for_digest(&stub, "Waiting on you (3)").await?;
    let blocking =
        mail.find("[Blocking] T-1 Refunds batch 3 · 1 min\nPlanner asks: \"Refund in full?\"");
    let other = mail.find("Team · 1 min\nPlanner asks: \"Which color?\"");
    ensure!(blocking.is_some() && blocking < other, "{mail}");
    let linked = mail
        .matches(&format!("/{team_id}/{space}/requests/R-"))
        .count();
    ensure!(linked == 3, "each request links its own page: {mail}");
    ensure!(!mail.contains("delivered a result"), "said once: {mail}");
    ensure!(
        !mail.contains("Globex") && !mail.contains("Private"),
        "{mail}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn digest_names_asking_agent_with_its_person_for_another_recipient() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    configure_security_email(&mut fixture.config, &stub)?;
    configure_digest_email(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    let (builder, received) = capture_auth(users_file_builder(fixture.config.clone()));
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.context("no public listener")?;
    let bob = browser_session(internal, "bob").await;
    let (agent, space) = agent_in_space((public, internal), &bob, "Team").await?;
    let members = "/v1/namespaces/team/spaces/team/members";
    let added = json!({"person":"alice","role":"contributor"});
    json_call(internal, ("POST", members), &bob, added, 201).await;
    let path = "/v1/namespaces/team/people";
    let people = json_call(internal, ("GET", path), &bob, Value::Null, 200).await;
    let mut people = people["items"].as_array().into_iter().flatten();
    let alice = people.find(|person| person["username"] == "alice");
    let alice = &alice.context("no alice")?["id"];
    let question = json!({"space_id":space,"to":alice,"question":"Which color?"});
    tool(public, &agent, "ask_question", question).await?;
    send_digests_to(&received.recv()?, "alice", (8, Duration::from_secs(1))).await?;

    let mail = wait_for(|| async {
        let mut digests = stub.messages().into_iter().filter_map(|mail| mail.text);
        Ok(digests.find(|text| text.contains("Waiting on you (1)")))
    })
    .await?;
    ensure!(
        mail.contains("bob's Planner asks: \"Which color?\""),
        "{mail}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn digest_asks_owner_to_confirm_goal_whose_checks_pass() -> Result<()> {
    let refused = ConfigurableReadPolicy::new(
        "get_goal",
        "test.goal_read",
        "Goal read refused.",
        Vec::new(),
    );
    refused.refuse_reads.store(true, Ordering::SeqCst);
    assert_achievement_digest(Arc::new(AllowAll), true).await?;
    assert_achievement_digest(Arc::new(refused), false).await
}

async fn assert_achievement_digest(policy: Arc<dyn CallerPolicy>, names_goal: bool) -> Result<()> {
    let goals = AchievementDigest::open().await?;
    let mail = goals.send(policy).await?;
    ensure!(
        mail.contains("G-1")
            && mail.contains("Launch plan") == names_goal
            && mail.contains("asks to confirm: \"Ready; Priced\""),
        "{mail}"
    );
    let preview = ">alice asks to confirm: &#34;Ready; Priced&#34;</div>";
    let html: Vec<_> = goals
        .stub
        .messages()
        .into_iter()
        .filter_map(|m| m.html)
        .collect();
    ensure!(html.iter().any(|html| html.contains(preview)), "{html:?}");
    goals.fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn digest_leaves_achievement_request_out_once_its_surface_is_off() -> Result<()> {
    let mut goals = AchievementDigest::open().await?;
    let release = &mut goals.fixture.config.release;
    release.insert("achievement_requests".into(), false);
    let mail = goals.send(Arc::new(AllowAll)).await?;
    ensure!(
        mail.contains("Waiting on you (1)") && !mail.contains("asks to confirm"),
        "{mail}"
    );
    goals.fixture.close().await;
    Ok(())
}

/// Alice's digest setup with a question and a goal waiting on her, its server stopped.
struct AchievementDigest {
    fixture: Fixture,
    stub: MailStub,
}

impl AchievementDigest {
    async fn open() -> Result<Self> {
        let stub = MailStub::start().await?;
        let mut fixture = Fixture::new().await;
        configure(&mut fixture.config);
        configure_security_email(&mut fixture.config, &stub)?;
        configure_digest_email(&mut fixture.config);
        let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
        fixture.config.users_file = Some(users);
        let (serving, (public, internal, _)) =
            serve(users_file_builder(fixture.config.clone())).await;
        let public = public.context("no public listener")?;
        let alice = browser_session(internal, "alice").await;
        let (agent, space) = agent_in_space((public, internal), &alice, "Team").await?;
        let people = "/v1/namespaces/team/people";
        let people = json_call(internal, ("GET", people), &alice, Value::Null, 200).await;
        let owner = &people["items"][0]["id"];
        // The oldest request heads the digest's preheader.
        pass_every_check(internal, &alice).await;
        let question = json!({"space_id":space,"to":owner,"question":"Which color?"});
        tool(public, &agent, "ask_question", question).await?;
        serving.abort();
        let _ = serving.await;
        Ok(Self { fixture, stub })
    }

    /// Serves the current config until alice's digest arrives.
    async fn send(&self, policy: Arc<dyn CallerPolicy>) -> Result<String> {
        let builder = users_file_builder(self.fixture.config.clone()).caller_policy(policy);
        let (builder, received) = capture_auth(builder);
        let (serving, _) = serve(builder).await;
        send_digests_to(&received.recv()?, "alice", (8, Duration::from_secs(1))).await?;
        let mail = wait_for(|| async {
            let mut digests = self
                .stub
                .messages()
                .into_iter()
                .filter_map(|mail| mail.text);
            Ok(digests.find(|text| text.contains("Waiting on you (")))
        })
        .await;
        serving.abort();
        let _ = serving.await;
        mail
    }
}

async fn pass_every_check(internal: SocketAddr, person: &str) {
    let goals = "/v1/namespaces/team/spaces/team/goals";
    let goal = json!({"title":"Launch plan", "outcome":"The team can use it",
        "checks":[{"wording":"Ready"}, {"wording":"Priced"}], "due":"2099-12-31"});
    json_call(internal, ("POST", goals), person, goal, 201).await;
    let pass = json!({"verdict":"pass", "evidence":"https://ci.example.com/runs/1",
        "wording_version":1});
    for check in ["C-1", "C-2"] {
        let findings = format!("{goals}/G-1/checks/{check}/findings");
        json_call(internal, ("POST", &findings), person, pass.clone(), 201).await;
    }
}

fn configure_digest_email(cfg: &mut ServerConfig) {
    cfg.notifier.activity_from = Some("activity@act.example.com".into());
    cfg.notifier.activity_key = Some(Secret::from("act-key".to_owned()));
    let unsubscribe = Secret::from("BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc".to_owned());
    cfg.notifications.unsubscribe_keys = BTreeMap::from([(1_u8, unsubscribe)]);
    cfg.emails.advanced.digest_every = Some("1s".into());
}

/// Bob, a Contributor in Alice's Team space, proposes an entry under each path.
async fn propose_as_contributor(
    internal: SocketAddr,
    (alice, bob): (&str, &str),
    paths: [&str; 2],
) -> Result<()> {
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let members = format!("{spaces}/team/members");
    let added = json!({"person":"bob","role":"contributor"});
    json_call(internal, ("POST", &members), alice, added, 201).await;
    let entries = format!("{spaces}/team/knowledge");
    for path in paths {
        let entry = json!({"path":path,"name":path,"summary":"How we do it","content":"Body"});
        json_call(internal, ("POST", &entries), bob, entry, 201).await;
    }
    Ok(())
}

/// The agent asks Alice two questions, one of them blocking, and hands her a result to review.
async fn ask_and_deliver(
    public: SocketAddr,
    agent: &str,
    (space, alice): (&str, &Value),
) -> Result<()> {
    let question = json!({"space_id":space,"to":alice,"question":"Which color?"});
    tool(public, agent, "ask_question", question).await?;
    let work = json!({"space_id":space,"title":"Refunds batch 3"});
    let task = tool(public, agent, "start_task", work).await?["task_id"].clone();
    let question = json!({
        "space_id":space,"to":alice,"question":"Refund in full?","task_id":task,"wait":true
    });
    tool(public, agent, "ask_question", question).await?;
    let work = json!({"space_id":space,"title":"Refund policy"});
    let task = tool(public, agent, "start_task", work).await?["task_id"].clone();
    let done = json!({
        "task_id":task,"state":"done","review":true,"reviewer":alice,
        "result":{"headline":"The emails match."}
    });
    tool(public, agent, "finish_task", done).await?;
    Ok(())
}

/// Has the person's own agent join a new space; returns its token and the space's ID.
async fn agent_in_space(
    (public, internal): (SocketAddr, SocketAddr),
    person: &str,
    name: &str,
) -> Result<(String, String)> {
    let spaces = "/v1/namespaces/team/spaces";
    let created = json!({"name":name});
    json_call(internal, ("POST", spaces), person, created, 201).await;
    let path = format!("{spaces}/{}/join-prompt?tool=other", name.to_lowercase());
    let prompt = json_call(internal, ("GET", &path), person, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), person, &prompt, "Planner").await;
    let code = prompt["join_code"].as_str().context("no join code")?;
    let space = prompt["space"]["id"].as_str().context("no space")?;
    join_space_agent(public, &agent, space, ("Planner", code, 200)).await;
    Ok((agent, space.to_owned()))
}

async fn tool(public: SocketAddr, agent: &str, name: &str, arguments: Value) -> Result<Value> {
    let response = mcp_tool_call(public, agent, name, arguments).await;
    let result = mounted_body(&response, 200)["result"].clone();
    ensure!(result["isError"] != true, "{result}");
    Ok(result["structuredContent"].clone())
}

async fn give_address(auth: &AuthState, username: &str) -> Result<Uuid> {
    let query = qeq("account", "id", "name", username);
    let row = auth.database.connection().query_one(&query).await?;
    let account: Uuid = col(&row.context("no account")?, 0)?;
    let address = format!("{username}@example.com");
    AccountInbound::new(auth.clone())
        .change_account_email(account, &address, Utc::now())
        .await?;
    Ok(account)
}

/// Gives the person an address and a digest that is due within a timer's length.
async fn send_digests_to(
    auth: &AuthState,
    username: &str,
    (hour, timer): (u8, Duration),
) -> Result<()> {
    let account = give_address(auth, username).await?;
    let setting = DigestSetting::builder()
        .account_id(account)
        .frequency(DigestFrequency::Daily)
        .hour(hour)
        .quiet_days(QuietDays::Send)
        .zone(TimeZone::UTC)
        .build();
    let emails = EmailSettings::builder().digest_every(timer).build();
    set_digest_setting(&auth.database, &setting, auth.clock.as_ref(), &emails).await?;
    Ok(())
}

/// Creates the Cartography org with alice as its admin and bob as a member; returns alice in it.
async fn second_org(auth: &AuthState, alice: &str, bob: &str) -> Result<Caller> {
    let slug = TenantSlug::try_from("cartography".to_owned())?;
    let creator = session_caller(auth, alice, "alice").await?;
    let account: Uuid = creator.account_id.context("alice's account")?.parse()?;
    let member = session_caller(auth, bob, "bob").await?;
    let org = NewOrg::builder()
        .details(TenantDetails::new("Cartography".to_owned(), slug)?)
        .creator(account)
        .channel(ActorChannel::Web)
        .build();
    let created = create_org(auth, org).await?;
    let owner = session_caller(auth, alice, "cartography").await?;
    let join = OrgPersonJoin::builder()
        .tenant_id(created.tenant.id.parse::<Uuid>()?)
        .actor_account_id(account)
        .target_account_id(
            member
                .account_id
                .context("bob's account")?
                .parse::<Uuid>()?,
        )
        .username("bob")
        .name("Bob")
        .role(OrgRole::Member)
        .caller(owner.clone())
        .build();
    add_org_person(auth, join).await?;
    Ok(owner)
}

async fn session_caller(auth: &AuthState, bearer: &str, namespace: &str) -> Result<Caller> {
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
async fn create_export_emails_download_link_to_person_who_started_it_on_web() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    let mut cfg = export_config(&fixture, &stub)?;
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg)).await?;
    let (_, started) = start_export(internal, &auth).await?;

    let mails = stub.wait_for_messages(1, BUDGET).await?;

    assert_eq!(mails.len(), 1);
    assert_eq!(mails[0].to.as_deref(), Some("alice@example.com"));
    let subject = mails[0].subject.as_deref();
    assert_eq!(subject, Some("Your export of Cartography is ready"));
    let text = mails[0].text.as_deref().context("the mail has no text")?;
    let export = started["id"].as_str().context("the export has no ID")?;
    let alice = browser_session(internal, "alice").await;
    let team_id = namespace_id(internal, &alice, "team").await?;
    let link = format!("http://localhost:8080/web/exports/{export}?namespace={team_id}");
    assert!(text.contains(&link), "{text}");
    assert!(text.contains("Lorebay keeps it until "), "{text}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn create_export_sends_no_email_when_account_is_stopped() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    let mut cfg = export_config(&fixture, &stub)?;
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg)).await?;
    let (account, _) = start_export(internal, &auth).await?;
    let conn = auth.database.connection();
    let sent = settled_export_mail(conn, account).await?;
    assert_eq!(sent.state, DeliveryState::Sent);

    let stop = Query::update()
        .table(Alias::new("account"))
        .value(Alias::new("stopped_at"), Utc::now().fixed_offset())
        .and_where(Expr::col(Alias::new("id")).eq(account))
        .to_owned();
    auth.database
        .write(async |tx| tx.execute(&stop).await)
        .await?;
    // Due again, the same email is decided a second time.
    due_again(&auth, sent.id).await?;
    let decided = settled_export_mail(conn, account).await?;

    assert_eq!(decided.state, DeliveryState::Skipped);
    assert_eq!(decided.reason.as_deref(), Some("account_stopped"));
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn restarted_account_gets_only_export_mail_from_after_restart() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    let mut cfg = export_config(&fixture, &stub)?;
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    let (serving, internal, auth) = serve_auth(users_file_builder(cfg)).await?;
    let (account, _) = start_export(internal, &auth).await?;
    let conn = auth.database.connection();
    let old = settled_export_mail(conn, account).await?;

    for stopped in [true, false] {
        auth.library
            .run_write(async |write| change_account_stop(write, account, stopped).await)
            .await?;
    }
    due_again(&auth, old.id).await?;
    let alice = browser_session(internal, "alice").await;
    request_export(internal, &alice).await;
    let mails = wait_for(|| async {
        let mails: Vec<_> = list_deliveries(conn, account)
            .await?
            .into_iter()
            .filter(|mail| mail.type_key == "exports.ready")
            .collect();
        let settled = mails
            .iter()
            .all(|mail| mail.state != DeliveryState::Pending);
        Ok((mails.len() == 2 && settled).then_some(mails))
    })
    .await?;

    let outcomes: Vec<_> = mails
        .into_iter()
        .map(|mail| (mail.id == old.id, mail.state, mail.reason))
        .collect();
    let skipped = Some("account_stopped".to_owned());
    assert_eq!(
        outcomes,
        [
            (true, DeliveryState::Skipped, skipped),
            (false, DeliveryState::Sent, None)
        ]
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

/// Sets a decided email to be decided a second time.
async fn due_again(auth: &AuthState, delivery: Uuid) -> Result<()> {
    let due = Query::update()
        .table(Alias::new("notification_delivery"))
        .value(Alias::new("state"), "pending")
        .value(Alias::new("next_attempt_at"), Utc::now().fixed_offset())
        .and_where(Expr::col(Alias::new("id")).eq(delivery))
        .to_owned();
    auth.database
        .write(async |tx| tx.execute(&due).await)
        .await?;
    Ok(())
}

/// The export's email once the worker has decided it.
async fn settled_export_mail(conn: &DatabaseConnection, account: Uuid) -> Result<DeliveryIntent> {
    wait_for(|| async {
        let mut mails = list_deliveries(conn, account).await?.into_iter();
        let export = mails.find(|mail| mail.type_key == "exports.ready");
        Ok(export.filter(|mail| mail.state != DeliveryState::Pending))
    })
    .await
}

/// A server with transactional mail whose users file holds alice.
fn export_config(fixture: &Fixture, stub: &MailStub) -> Result<ServerConfig> {
    let mut cfg = fixture.config.clone();
    cfg.sign_in.fresh_for = Some("15m".into());
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    cfg.users_file = Some(users);
    configure_security_email(&mut cfg, stub)?;
    cfg.notifier.transactional_from = Some("account@tx.example.com".into());
    cfg.notifier.transactional_key = Some(Secret::from("tx-key".to_owned()));
    Ok(cfg)
}

/// Alice, with her address known, starts an export of a new space, Cartography, as a page does.
async fn start_export(internal: SocketAddr, auth: &AuthState) -> Result<(Uuid, Value)> {
    let alice = browser_session(internal, "alice").await;
    let account = give_address(auth, "alice").await?;
    let spaces = ("POST", "/v1/namespaces/team/spaces");
    json_call(internal, spaces, &alice, json!({"name":"Cartography"}), 201).await;
    let started = request_export(internal, &alice).await;
    Ok((account, started))
}

async fn request_export(internal: SocketAddr, cookie: &str) -> Value {
    let headers = format!(
        "Content-Type: application/json\r\nIdempotency-Key: {}\r\n",
        Uuid::now_v7()
    );
    let body = json!({"space":"cartography"}).to_string();
    let exports = "/v1/namespaces/team/exports";
    let create = ("POST", exports, Some(cookie), &*headers, &*body);
    mounted_body(&mounted_request(internal, create).await, 201)
}

#[tokio::test]
async fn account_inbound_email_changes_send_each_replaced_address_once() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    fixture.config.identity.sign_up = SignUpMode::Open;
    let (account, saved_previous) = seed_email_changes_before_intake(&fixture).await?;
    let mut cfg = fixture.config.clone();
    cfg.roles = vec![ProcessRole::Serve, ProcessRole::Work];
    configure_security_email(&mut cfg, &stub)?;
    verify_email_changes(fixture, stub, cfg, account, saved_previous).await
}

pub(super) fn configure_security_email(cfg: &mut ServerConfig, stub: &MailStub) -> Result<()> {
    cfg.notifier.adapter = NotifierAdapter::Mailgun;
    cfg.notifier.security_from = Some("security@sec.example.com".into());
    cfg.notifier.security_key = Some(Secret::from("sec-key".to_owned()));
    cfg.notifier.mailgun_api_url = Some(stub.base_url()?);
    Ok(())
}

async fn verify_email_changes(
    fixture: Fixture,
    stub: MailStub,
    cfg: ServerConfig,
    account: Uuid,
    saved_previous: Vec<PrevEmail>,
) -> Result<()> {
    let (serving, _, auth) = serve_auth(Server::builder(cfg.clone())).await?;
    let mails = stub.wait_for_messages(2, BUDGET).await?;
    let recips: BTreeSet<_> = mails.iter().filter_map(|m| m.to.as_deref()).collect();
    assert_eq!(
        recips,
        BTreeSet::from(["alice-a@example.com", "alice-b@example.com"])
    );
    assert!(mails.iter().all(|m| m.domain == "sec.example.com"));
    let conn = auth.database.connection();
    assert_eq!(list_deliveries(conn, account).await?.len(), 2);

    let before_seq = wait_for_consumer_seq(conn, 1).await?;
    serving.abort();
    let _ = serving.await;
    reset_consumer_position(&auth.database, account, &saved_previous).await?;
    drop(auth);

    let (retry_serving, _, retry_auth) = serve_auth(Server::builder(cfg.clone())).await?;
    let retry_conn = retry_auth.database.connection();
    wait_for_consumer_seq(retry_conn, before_seq).await?;
    sleep(Duration::from_millis(300)).await;
    let parked = Query::select()
        .column(Alias::new("event_id"))
        .from(Alias::new("parked_event"))
        .to_owned();
    assert_eq!(retry_conn.query_all(&parked).await?.len(), 0);
    assert_eq!(stub.messages().len(), 2);
    assert_eq!(list_deliveries(retry_conn, account).await?.len(), 2);
    retry_serving.abort();
    let _ = retry_serving.await;
    verify_berlin_slot_and_mixed_batch(&retry_auth.database, &stub, cfg, account).await?;
    drop(retry_auth);
    fixture.close().await;
    Ok(())
}

async fn verify_berlin_slot_and_mixed_batch(
    database: &Database,
    stub: &MailStub,
    mut cfg: ServerConfig,
    account: Uuid,
) -> Result<()> {
    database
        .write(async |tx| {
            let up = Query::update()
                .table(Alias::new("account"))
                .value(Alias::new("time_zone"), "Europe/Berlin")
                .and_where(Expr::col(Alias::new("id")).eq(account))
                .to_owned();
            tx.execute(&up).await?;
            del_digest_setting(tx, account).await
        })
        .await?;
    cfg.notifier.activity_from = Some("activity@act.example.com".into());
    cfg.notifier.activity_key = Some(Secret::from("act-key".to_owned()));
    let uk = Secret::from("BwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwcHBwc".to_owned());
    cfg.notifications.unsubscribe_keys = BTreeMap::from([(1_u8, uk)]);
    cfg.emails.advanced.digest_every = Some("3s".into());
    let request_id = seed_short_digest_and_mixed_batch(&cfg, account).await?;
    sleep(Duration::from_millis(3100)).await;

    let (work_serving, _, work_auth) = serve_auth(Server::builder(cfg)).await?;
    wait_for(|| async {
        let m = stub.messages();
        let sec = m
            .iter()
            .any(|x| x.to.as_deref() == Some("alice-c@example.com"));
        let dig = m.iter().any(|x| {
            x.domain == "act.example.com" && x.to.as_deref() == Some("alice-d@example.com")
        });
        Ok((sec && dig).then_some(()))
    })
    .await?;

    sleep(Duration::from_millis(200)).await;
    let msgs = stub.messages();
    let dig_mails: Vec<_> = msgs
        .iter()
        .filter(|m| m.domain == "act.example.com" && m.to.as_deref() == Some("alice-d@example.com"))
        .collect();
    assert!(!dig_mails.is_empty());
    assert!(
        dig_mails
            .iter()
            .all(|m| m.fields.contains_key("h:List-Unsubscribe"))
    );
    let deliveries = list_deliveries(work_auth.database.connection(), account).await?;
    let req = deliveries
        .iter()
        .find(|d| d.id == request_id)
        .context("missing delivery")?;
    assert_eq!(req.state, DeliveryState::Pending);
    let dig_sent: Vec<_> = deliveries
        .iter()
        .filter(|d| d.purpose == "digest" && d.state == DeliveryState::Sent)
        .collect();
    let dig_keys: HashSet<_> = dig_sent.iter().map(|d| &d.source_key).collect();
    assert_eq!(dig_sent.len(), dig_keys.len());
    assert_eq!(dig_mails.len(), dig_keys.len());
    work_serving.abort();
    let _ = work_serving.await;
    Ok(())
}

async fn del_digest_setting(tx: &DatabaseTransaction, account: Uuid) -> Result<(), DbErr> {
    let q = Query::delete()
        .from_table(Alias::new("digest_setting"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    tx.execute(&q).await?;
    Ok(())
}

async fn seed_short_digest_and_mixed_batch(cfg: &ServerConfig, account: Uuid) -> Result<Uuid> {
    let (router, auth) = build_auth(cfg).await?;
    let (now, req_id) = (Utc::now().fixed_offset(), Uuid::now_v7());
    let (d, e, k) = (
        TimeDelta::seconds(5),
        TimeDelta::hours(1),
        TimeDelta::days(1),
    );
    let (due, exp, kept) = (now - d, now + e, now + k);
    auth.database
        .write(async |tx| {
            db_insert! { tx, "notification_delivery";
                "id" => req_id, "source_key" => format!("test-req:{req_id}"), "slot_at" => Some(due),
                "purpose" => "request", "recipient_kind" => "account", "recipient_id" => account,
                "type_key" => "requests.waiting", "fields" => json!({}), "class" => "activity",
                "lane" => 1_i16, "due_at" => due, "expires_at" => exp, "state" => "pending",
                "attempts" => 0_i32, "next_attempt_at" => due, "kept_until" => kept,
                "created_at" => now, "updated_at" => now
            };
            Ok::<_, DbErr>(())
        })
        .await?;
    let ds = DigestSetting::builder()
        .account_id(account)
        .frequency(DigestFrequency::Daily)
        .hour(8_u8)
        .quiet_days(QuietDays::Send)
        .zone(TimeZone::get("Europe/Berlin")?)
        .build();
    let emails = EmailSettings::builder()
        .digest_every(Duration::from_secs(3))
        .build();
    set_digest_setting(&auth.database, &ds, auth.clock.as_ref(), &emails).await?;
    AccountInbound::new(auth.clone())
        .change_account_email(account, "alice-d@example.com", Utc::now())
        .await?;
    drop(router);
    auth.database.connection().clone().close().await?;
    Ok(req_id)
}

async fn verify_core_notification_read_rules(
    auth: &AuthState,
    org: Uuid,
    person: Uuid,
) -> Result<()> {
    let ids: [Uuid; 9] = from_fn(|_| Uuid::now_v7());
    let &[other_t, del_t, rem_p, left_p, act_p, ..] = &ids;
    seed_core_read_fixture(&auth.database, org, person, &ids).await?;
    let a = Actor::builder()
        .kind(ActorKind::Person)
        .person_id(rem_p)
        .channel(ActorChannel::Web)
        .build();
    let m = ("person.removed", "RemovePerson", other_t);
    let ev_id = append_ev(auth, m, Some(a), vec![]).await?;
    let conn = auth.database.connection();
    let links = [(org, person), (org, rem_p), (org, left_p), (del_t, act_p)];
    ensure!(active_tenant_links_in(conn, &links).await? == HashSet::from([(org, person)]));
    assert_core_decisions(conn, org, person, &ids, ev_id).await
}

async fn append_ev(
    auth: &AuthState,
    meta: (&str, &str, Uuid),
    actor: Option<Actor>,
    recips: Vec<Uuid>,
) -> Result<Uuid> {
    let mut ev = Event::builder()
        .id(Uuid::now_v7())
        .kind(meta.0)
        .schema_version(1_i16)
        .operation(meta.1)
        .occurred_at(Utc::now())
        .tenant_id(Some(meta.2))
        .recipients(recips)
        .build();
    ev.actor = actor;
    let id = ev.id;
    let tx = auth.database.begin_write().await?;
    auth.library.events().append(&tx, &[ev]).await?;
    auth.library.finish_write(tx, &[], None).await?;
    Ok(id)
}

async fn seed_core_read_fixture(
    database: &Database,
    org: Uuid,
    person: Uuid,
    ids: &[Uuid; 9],
) -> Result<()> {
    let [t1, t2, p1, p2, p3, s1, s2, kw, pg] = *ids;
    let now = Utc::now().fixed_offset();
    let reg = ErasureRegistry::new(storage_purge_functions(), Vec::new())?;
    database
        .write(async |tx| {
            for (id, name, del) in [(t1, "Other", None), (t2, "Gone", Some(now))] {
                db_insert! { tx, "space_tenant"; "id" => id, "name" => name, "slug" => id.to_string(), "created_at" => now, "deleted_at" => del };
            }
            for (id, tid, name, rem, left) in [(p1, org, "Removed", Some(now), false), (p2, org, "Left", None, true), (p3, t2, "Active", None, false)] {
                db_insert! { tx, "space_person";
                    "id" => id, "tenant_id" => tid, "username" => id.to_string(), "name" => name,
                    "name_folded" => name.to_ascii_lowercase(), "created_at" => now, "removed_at" => rem, "left" => left,
                    "context_owner" => Uuid::now_v7()
                };
            }
            for (id, name) in [(s1, "Admitted Space"), (s2, "Hidden Space")] {
                db_insert! { tx, "space";
                    "id" => id, "tenant_id" => org, "name" => name, "join_code" => format!("j-{id}"),
                    "link_token" => format!("l-{id}"),
                    "agent_ok" => true, "agent_role" => "contributor", "next_task_number" => 1_i64,
                    "next_knowledge_number" => 1_i64, "next_agent_file_number" => 1_i64,
                    "next_person_request_number" => 1_i64, "created_at" => now, "updated_at" => now
                };
            }
            db_insert! { tx, "member";
                "id" => Uuid::now_v7(), "tenant_id" => org, "space_id" => s1, "account_id" => person, "state" => "active",
                "role" => "contributor", "own_role" => "contributor", "admitted_at" => Some(now), "created_at" => now, "updated_at" => now,
                "context_revision" => Uuid::now_v7()
            };
            db_insert! { tx, "space_knowledge";
                "id" => kw, "tenant_id" => org, "space_id" => s1, "number" => 1_i64, "path" => "doc.md",
                "link_token" => "k0000001", "rule" => false, "deleted_at" => Some(now), "created_at" => now, "updated_at" => now
            };
            let erasures = [(kw, ErasureCause::Removal), (pg, ErasureCause::Deletion)].map(|(id, c)| {
                let sc = Scope::builder().kind(ScopeKind::Record).id(id).build();
                Erasure::builder().scope(sc).tenant_id(Some(org)).space_id(Some(s1)).cause(c).class(PurgeClass::Hour).build()
            });
            erase(tx, &reg, &erasures, &ErasureParts::new()).await.map_err(|e| DbErr::Custom(e.to_string()))?;
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

async fn assert_core_decisions(
    conn: &DatabaseConnection,
    org: Uuid,
    person: Uuid,
    ids: &[Uuid; 9],
    ev_id: Uuid,
) -> Result<()> {
    let [t1, _, p1, _, _, s1, s2, kw, pg] = *ids;
    let cands: Vec<_> = [
        ("spaces.removed", Some(s2), vec![], None),
        (
            "knowledge.out_of_date",
            Some(s1),
            vec![("knowledge".into(), kw)],
            None,
        ),
        ("spaces.added", Some(s1), vec![("task".into(), pg)], None),
        ("spaces.added", None, vec![("tenant".into(), t1)], None),
        ("tenancy.removed_from_org", None, vec![], Some(ev_id)),
    ]
    .into_iter()
    .map(|(k, sp, r, ev)| {
        NotificationReadCandidate::builder()
            .agent_id(None)
            .event_id(ev)
            .id(Uuid::now_v7())
            .kind(NotificationObjectKind::Notice)
            .refs(r)
            .space_id(sp)
            .type_key(k)
            .build()
    })
    .collect();
    let dec = read_notifications_in(conn, Some(org), Some(person), &cands).await?;
    ensure!(dec[&cands[2].id] == NotificationReadDecision::Denied);
    ensure!(dec[&cands[3].id] == NotificationReadDecision::Denied);
    for (i, skip, exp) in [
        (0, vec![s2], None),
        (1, vec![kw], Some((s1, "Admitted Space"))),
        (4, vec![t1, p1], None),
    ] {
        let NotificationReadDecision::Ready {
            names,
            unresolved_ids,
            ..
        } = &dec[&cands[i].id]
        else {
            anyhow::bail!("unexpected Denial");
        };
        if let Some((id, want)) = exp {
            ensure!(names.get(&id).map(String::as_str) == Some(want));
        }
        ensure!(
            skip.iter()
                .all(|id| !names.contains_key(id) && !unresolved_ids.contains(id))
        );
    }
    Ok(())
}

#[tokio::test]
async fn read_decisions_hides_deleted_task_title_and_removed_decider() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    let (builder, received) = capture_auth(users_file_builder(fixture.config.clone()));
    let (serving, (public, internal, _)) = serve(builder).await;
    let (public, auth) = (public.context("no public listener")?, received.recv()?);
    let (alice, bob) = (
        browser_session(internal, "alice").await,
        browser_session(internal, "bob").await,
    );
    let (task_id, alice_pid, ev_id) =
        seed_answered_task_question((public, internal), &auth, &alice, &bob).await?;
    tombstone_record(&auth, task_id, ErasureCause::Deletion).await?;
    tombstone_record(&auth, alice_pid, ErasureCause::Removal).await?;
    let caller = session_caller(&auth, &bob, "team").await?;
    let tx = begin_read(auth.database.connection()).await?;
    let reads = read_decisions_in(
        &tx,
        &caller,
        &AllowAll,
        (
            &"http://localhost:8080".parse()?,
            &LibrarySettings::builder()
                .public_url("http://localhost:8080")
                .web_base("http://localhost:8080")
                .mcp_path("/mcp")
                .server_name("Lorebay")
                .server_version("0.1.4")
                .authorization_server("http://localhost:8080")
                .build(),
        ),
        &[ev_id],
    )
    .await?;
    tx.rollback().await?;
    let read = reads.get(&ev_id).context("missing decision read")?;
    ensure!(read.target_key.as_deref() == Some("T-1"), "{read:?}");
    ensure!(read.target_title.is_none(), "{read:?}");
    ensure!(!read.names.contains_key(&alice_pid), "{read:?}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn read_decisions_hides_unreadable_task_title() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    fixture.config.bases.web = Some("http://localhost:8080".parse()?);
    let (builder, received) = capture_auth(users_file_builder(fixture.config.clone()));
    let (serving, (public, internal, _)) = serve(builder).await;
    let (public, auth) = (public.context("no public listener")?, received.recv()?);
    let (alice, bob) = (
        browser_session(internal, "alice").await,
        browser_session(internal, "bob").await,
    );
    let (_, _, ev_id) =
        seed_answered_task_question((public, internal), &auth, &alice, &bob).await?;
    let policy = ConfigurableReadPolicy::new(
        "get_task",
        "test.task_read",
        "Task read refused.",
        Vec::new(),
    );
    policy.refuse_reads.store(true, Ordering::SeqCst);
    let caller = session_caller(&auth, &bob, "team").await?;
    let tx = begin_read(auth.database.connection()).await?;
    let reads = read_decisions_in(
        &tx,
        &caller,
        &policy,
        (
            &"http://localhost:8080".parse()?,
            &LibrarySettings::builder()
                .public_url("http://localhost:8080")
                .web_base("http://localhost:8080")
                .mcp_path("/mcp")
                .server_name("Lorebay")
                .server_version("0.1.4")
                .authorization_server("http://localhost:8080")
                .build(),
        ),
        &[ev_id],
    )
    .await?;
    tx.rollback().await?;
    let read = reads.get(&ev_id).context("missing decision read")?;
    ensure!(
        read.target_key.as_deref() == Some("T-1") && read.target_title.is_none(),
        "{read:?}"
    );
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}

async fn seed_answered_task_question(
    (public, internal): (SocketAddr, SocketAddr),
    auth: &AuthState,
    alice: &str,
    bob: &str,
) -> Result<(Uuid, Uuid, Uuid)> {
    let (agent, space) = agent_in_space((public, internal), alice, "Team").await?;
    let team = "/v1/namespaces/team/spaces/team";
    let add = json!({"person": "bob", "role": "contributor"});
    json_call(
        internal,
        ("POST", &format!("{team}/members")),
        alice,
        add,
        201,
    )
    .await;
    let people = json_call(
        internal,
        ("GET", "/v1/namespaces/team/people"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let alice_pid: Uuid = people["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["username"] == "alice")
        .context("missing alice")?["id"]
        .as_str()
        .context("alice id")?
        .parse()?;
    let args = json!({"space_id": space, "title": "Secret deleted title"});
    let task = tool(public, &agent, "start_task", args).await?;
    let ask =
        json!({"to": alice_pid, "question": "When?", "options": [], "task_id": task["task_id"]});
    let asked = json_call(
        internal,
        ("POST", &format!("{team}/requests/ask")),
        bob,
        ask,
        201,
    )
    .await;
    let req_id = asked["id"].as_str().context("req id")?;
    let answer = json!({"text": "Final answer"});
    json_call(
        internal,
        ("POST", &format!("{team}/requests/{req_id}/answer")),
        alice,
        answer,
        200,
    )
    .await;
    let conn = auth.database.connection();
    let task_id = query_uuid(conn, "space_task", "number", 1_i64).await?;
    let ev_id = query_uuid(conn, "event", "kind", "request.resolved").await?;
    Ok((task_id, alice_pid, ev_id))
}

async fn query_uuid<V: Into<SimpleExpr>>(
    conn: &DatabaseConnection,
    table: &str,
    key: &str,
    val: V,
) -> Result<Uuid> {
    let row = conn
        .query_one(&qeq(table, "id", key, val))
        .await?
        .with_context(|| format!("missing {table}"))?;
    col(&row, 0)
}

fn col<T: TryGetable>(r: &QueryResult, i: usize) -> Result<T> {
    Ok(r.try_get_by_index(i)?)
}

fn qeq<V: Into<SimpleExpr>>(table: &str, cols: &str, key: &str, val: V) -> SelectStatement {
    Query::select()
        .columns(cols.split(',').map(Alias::new))
        .from(Alias::new(table))
        .and_where(Expr::col(Alias::new(key)).eq(val))
        .to_owned()
}

fn capture_auth(builder: ServerBuilder) -> (ServerBuilder, Receiver<AuthState>) {
    let (send, recv) = channel();
    let cap = Arc::new(Mutex::new(Some(send)));
    let b = builder.initialize(move |app: &AppState| {
        if let Some(tx) = cap.lock().unwrap().take() {
            let _ = tx.send(AuthState::from_ref(app));
        }
        Ok(())
    });
    (b, recv)
}

async fn build_auth(cfg: &ServerConfig) -> Result<(Router, AuthState)> {
    let (b, recv) = capture_auth(Server::builder(cfg.clone()));
    Ok((b.build().await?, recv.recv()?))
}

pub(super) async fn serve_auth(
    b: ServerBuilder,
) -> Result<(JoinHandle<Result<()>>, SocketAddr, AuthState)> {
    let (b, recv) = capture_auth(b);
    let (h, (_, internal, _)) = serve(b).await;
    Ok((h, internal, recv.recv()?))
}

async fn seed_email_changes_before_intake(fixture: &Fixture) -> Result<(Uuid, Vec<PrevEmail>)> {
    let (router, auth) = build_auth(&fixture.config).await?;
    let inbound = AccountInbound::new(auth.clone());
    let outside = OutsideAccount::builder()
        .issuer("https://id.example.com")
        .subject("alice-email-history")
        .email(Some("alice-a@example.com".into()))
        .email_verified(true)
        .build();
    let account = inbound.ensure_account(outside).await?;
    for email in ["alice-b@example.com", "alice-c@example.com"] {
        inbound
            .change_account_email(account, email, Utc::now())
            .await?;
    }
    let conn = auth.database.connection();
    ensure!(list_deliveries(conn, account).await?.is_empty());
    let c = "event_id,event_xid,event_seq,address,created_at";
    let q = qeq("account_previous_email", c, "account_id", account);
    let mut saved = Vec::new();
    for r in conn.query_all(&q).await? {
        let p = PrevEmail(
            col(&r, 0)?,
            col(&r, 1)?,
            col(&r, 2)?,
            col(&r, 3)?,
            col(&r, 4)?,
        );
        saved.push(p);
    }
    ensure!(saved.len() == 2, "expected 2 account_previous_email rows");
    drop(router);
    conn.clone().close().await?;
    Ok((account, saved))
}

async fn wait_for<T, F, Fut>(mut f: F) -> Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Option<T>>>,
{
    timeout(BUDGET, async {
        loop {
            if let Some(v) = f().await? {
                return Ok::<_, anyhow::Error>(v);
            }
            sleep(POLL).await;
        }
    })
    .await?
}

async fn consumer_names(conn: &DatabaseConnection) -> Result<Vec<String>> {
    Ok(notification_instances(conn)
        .await?
        .into_iter()
        .map(|i| i.consumer())
        .collect())
}

async fn reset_consumer_position(
    database: &Database,
    account: Uuid,
    saved_previous: &[PrevEmail],
) -> Result<()> {
    let names = consumer_names(database.connection()).await?;
    database
        .write(async |tx| {
            let cs = "position_xid,position_seq,published_xid,published_seq";
            let cols = cs.split(',').map(|c| (Alias::new(c), 0_i64.into()));
            let q = Query::update()
                .table(Alias::new("consumer_position"))
                .values(cols)
                .and_where(Expr::col(Alias::new("consumer")).is_in(names))
                .to_owned();
            tx.execute(&q).await?;
            for r in saved_previous {
                db_insert! { tx, "account_previous_email", conflict "event_id";
                    "event_id" => r.0, "account_id" => account, "event_xid" => r.1,
                    "event_seq" => r.2, "address" => r.3.clone(), "created_at" => r.4.fixed_offset()
                };
            }
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}

async fn wait_for_consumer_seq(conn: &DatabaseConnection, min_seq: i64) -> Result<i64> {
    let names = consumer_names(conn).await?;
    wait_for(|| async {
        let q = Query::select()
            .column(Alias::new("position_seq"))
            .from(Alias::new("consumer_position"))
            .and_where(Expr::col(Alias::new("consumer")).is_in(names.clone()))
            .to_owned();
        let min_pos = conn
            .query_all(&q)
            .await?
            .into_iter()
            .filter_map(|r| col::<i64>(&r, 0).ok())
            .min();
        Ok(min_pos.filter(|&s| s >= min_seq))
    })
    .await
}
