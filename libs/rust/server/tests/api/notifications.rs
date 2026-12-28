use std::array::from_fn;
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use axum::extract::{FromRef, FromRequestParts};
use axum::http::Request;
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, AuthState, NewOrg, OrgPersonJoin, OrgRole, TenantDeletionError, VerifiedCaller,
    add_org_person, create_org, delete_org_tenant,
};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, Caller, Event, LibrarySettings, NotificationObjectKind,
    NotificationReadCandidate, NotificationReadDecision, TenantDetails, TenantError, TenantSlug,
    active_tenant_links_in, read_decisions_in, read_notifications_in,
};
use lorebay_database::{Database, begin_read};
use lorebay_http::{ListenerKind, TargetNamespace};
use lorebay_jobs::ProcessRole;
use lorebay_notifications::{
    Action, EmailRule, Fields, HostKind, InboxQuery, KindGroup, NotificationClass,
    NotificationType, NotifierAdapter, RenderContext, RenderedText, TypeHandler, UpdateKind,
    list_deliveries, list_inbox,
};
use lorebay_server::{AppState, ServerBuilder, ServerConfig};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
    purge_functions as storage_purge_functions,
};
use lorebay_testkit::MailStub;
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SelectStatement, SimpleExpr};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr, QueryResult, TryGetable};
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

/// Alice's digest setup with a question and a goal waiting on her, its server stopped.

/// Bob, a Contributor in Alice's Team space, proposes an entry under each path.

/// The agent asks Alice two questions, one of them blocking, and hands her a result to review.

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

/// Sets a decided email to be decided a second time.

/// The export's email once the worker has decided it.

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

pub(super) fn configure_security_email(cfg: &mut ServerConfig, stub: &MailStub) -> Result<()> {
    cfg.notifier.adapter = NotifierAdapter::Mailgun;
    cfg.notifier.security_from = Some("security@sec.example.com".into());
    cfg.notifier.security_key = Some(Secret::from("sec-key".to_owned()));
    cfg.notifier.mailgun_api_url = Some(stub.base_url()?);
    Ok(())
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

pub(super) async fn serve_auth(
    b: ServerBuilder,
) -> Result<(JoinHandle<Result<()>>, SocketAddr, AuthState)> {
    let (b, recv) = capture_auth(b);
    let (h, (_, internal, _)) = serve(b).await;
    Ok((h, internal, recv.recv()?))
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
