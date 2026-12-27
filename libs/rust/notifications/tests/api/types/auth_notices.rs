use chrono::TimeDelta;
use futures_util::future::BoxFuture;
use std::collections::{BTreeMap, HashMap};
use std::io;
use std::net::SocketAddr;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode};
use lorebay_auth::{
    AgentCaller, AgentSignInTimers, AuthState, JoinSpaceInput, join_space,
    remove_expired_credentials,
};
use lorebay_core::{
    ActorChannel, Caller, Event, FactsReader, LogHandler, OrgRole, Position, TenantKind,
    get_space_join_prompt, moment_facts, read_events,
};
use lorebay_http::PageSizes;
use lorebay_http::{ClientIp, ListenerKind};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    CurrentNotification, DeliveryState, EmailClass, NotificationFacts, TypeRegistry, core_types,
    list_deliveries, list_inbox,
};
use serde_json::{Value, json};
use tower::ServiceExt;
use url::Url;

use crate::delivery::email_consumer;
use crate::helpers::{
    CapturingNotifier, InboxHarness, TestClock, TestDatabase, run_worker, until, values,
    worker_settings,
};
use crate::inbox::inbox_query;
use crate::pipeline::{Directory, commit_part};

#[expect(
    clippy::too_many_lines,
    reason = "one Auth production, duplicate consumption and delivery scenario"
)]
pub(super) async fn check(db: &TestDatabase) -> Result<()> {
    let (mut harness, first, tokens, client) = produced_sign_in(db).await?;
    let (status, _) = harness
        .patch_settings(
            "password:alice",
            json!({"waiting_on_you": "off", "digest": {"frequency": "off"}}),
        )
        .await?;
    assert_eq!(status, StatusCode::OK);
    let mut events = produce_lifecycle(&mut harness, (&first, tokens, client)).await?;
    let (space_removed, removed) = produced_removal(&harness, &first).await?;
    let mut audited = events.clone();
    audited.extend([space_removed, removed.clone()]);
    let text_emitters = audited
        .iter()
        .filter(|event| {
            event.metadata.contains_key("agent_name")
                || event.metadata.get("tool").is_some_and(|tool| {
                    event.kind != "agent_sign_in.unused"
                        || !(tool.is_null()
                            || tool.as_str().is_some_and(|code| {
                                lorebay_core::JOIN_PROMPT_TOOLS.contains(&code)
                            }))
                })
        })
        .map(|event| event.kind.as_str())
        .collect::<Vec<_>>();
    assert!(
        text_emitters.is_empty(),
        "display text outside facts: {text_emitters:?}"
    );
    audit_notices(db, &audited).await?;
    let event = &first;
    let names = moment_facts(
        db.database.connection(),
        &FactsReader::Recipient {
            account_id: harness.account,
            person_ids: vec![harness.person],
        },
        &events.iter().map(|item| item.id).collect::<Vec<_>>(),
    )
    .await?;
    let clock = Arc::new(TestClock::new(event.occurred_at + TimeDelta::seconds(21)));
    let mut directory = Directory {
        accounts: HashMap::from([(harness.person, harness.account)]),
        database: Some(db.database.clone()),
        ..Directory::default()
    };
    directory
        .addresses
        .insert(harness.account, "member@example.test".into());
    directory
        .zones
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(harness.account, "Europe/Berlin".into());
    let agent = event
        .refs
        .outermost
        .as_ref()
        .context("real agent reference")?
        .id;
    directory
        .names
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(agent, "Renamed after the notice".into());
    for notice in &events {
        let mut current = names.get(&notice.id).cloned().unwrap_or_default();
        if notice.id == event.id {
            current.insert(agent, "Renamed after the notice".into());
        }
        directory.current.insert(
            (harness.account, notice.id),
            CurrentNotification::Ready(NotificationFacts::builder().names(values(current)).build()),
        );
    }
    let consumer = Arc::new(email_consumer(
        core_types(),
        directory.clone(),
        Arc::new(InProcessLiveBus::new(100)),
        clock.clone(),
        vec![
            EmailClass::Security,
            EmailClass::Transactional,
            EmailClass::Activity,
        ],
    )?);
    db.register(consumer.clone()).await?;
    events.push(removed.clone());
    let read = consumer.read(&db.database, &events).await?;
    for notice in &events {
        for _ in 0..2 {
            commit_part(&db.database, &consumer, notice, &read, None).await?;
        }
    }
    let rows = list_inbox(
        db.database.connection(),
        &inbox_query(harness.account, harness.tenant, 10),
    )
    .await?;
    assert_eq!(rows.len(), 6);
    assert_eq!(
        rows.iter()
            .find(|row| row.event_id == removed.id)
            .context("retained removal Inbox")?
            .type_key,
        "agents.disconnected"
    );
    let cut_off = rows
        .iter()
        .find(|row| row.type_key == "agents.sign_in_cut_off")
        .context("cut-off sign-in inbox row")?;
    assert_eq!(
        (cut_off.kind.as_deref(), cut_off.agent_id),
        (Some("security"), Some(agent))
    );
    let created = rows
        .iter()
        .find(|row| row.event_id == event.id)
        .context("new sign-in inbox row")?;
    assert_eq!(created.agent_id, Some(agent));
    assert_eq!(
        list_deliveries(db.database.connection(), harness.account)
            .await?
            .len(),
        5
    );
    let words = super::render(&directory, created, Some((harness.account, harness.person))).await?;
    assert_eq!(words.subject, "New sign-in for Harbor");
    let notifier = Arc::new(CapturingNotifier::default());
    let jobs = run_worker(
        db,
        TypeRegistry::new(core_types())?,
        worker_settings(directory, clock, notifier.clone(), None)?,
    )
    .await?;
    let sent = until(async || {
        let rows = list_deliveries(db.database.connection(), harness.account).await?;
        Ok(
            (rows.len() == 5 && rows.iter().all(|row| row.state == DeliveryState::Sent))
                .then_some(rows),
        )
    })
    .await;
    jobs.stop().await;
    sent?;
    let mail = notifier.emails();
    assert_eq!(mail.len(), 5);
    assert_eq!(
        mail.iter()
            .filter(|mail| mail.text.contains("Harbor"))
            .count(),
        1
    );
    assert_eq!(
        mail.iter()
            .filter(|mail| {
                mail.text.contains("Your sign-in is unused\n")
                    && mail.text.contains("\nFrom Workbench in ")
            })
            .count(),
        1
    );
    assert_eq!(
        mail.iter()
            .filter(|mail| {
                mail.text
                    .contains("Lorebay disconnected Workbench for Renamed after the notice")
                    && mail
                        .text
                        .contains("its credentials were used again after being replaced.")
            })
            .count(),
        1
    );
    for mail in &mail {
        assert!(mail.text.contains("Workbench"));
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one Auth join, committed-event visibility and rename setup flow"
)]
async fn produced_sign_in(db: &TestDatabase) -> Result<(InboxHarness, Event, Value, String)> {
    let harness = InboxHarness::new(db).await?;
    let space = harness.space("alice").await?;
    let (connection, tokens, client, _) = create_connection(&harness.auth).await?;
    let person = notice_owner(&harness);
    let prompt = get_space_join_prompt(&harness.auth.library, &person, &space.to_string()).await?;
    let caller = AgentCaller::builder()
        .tenant_id(harness.tenant.to_string())
        .account_id(harness.account.to_string())
        .person_id(harness.person.to_string())
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .agent_sign_in_id(connection)
        .agent(None)
        .build();
    let joined = join_space(
        &harness.auth,
        &caller,
        JoinSpaceInput {
            name: Some("Harbor".into()),
            join_code: Some(prompt.join_code.clone()),
            target_space: None,
            rename_of: None,
            new_agent: false,
            session: None,
        },
        None,
    )
    .await?;
    let event = until(async || {
        Ok(
            read_events(db.database.connection(), Position::default(), 1000)
                .await?
                .into_iter()
                .find(|event| {
                    event.tenant_id == Some(harness.tenant) && event.kind == "agent_sign_in.created"
                }),
        )
    })
    .await?;
    assert_eq!(event.recipients, [harness.person]);
    assert_eq!(
        event
            .refs
            .record
            .as_ref()
            .context("connection reference")?
            .kind,
        "agent_sign_in"
    );
    join_space(
        &harness.auth,
        &caller,
        JoinSpaceInput {
            name: Some("Renamed after the notice".into()),
            join_code: Some(prompt.join_code),
            target_space: None,
            rename_of: Some(joined.agent.context("created identity")?.id),
            new_agent: false,
            session: None,
        },
        None,
    )
    .await?;
    Ok((harness, event, tokens, client))
}

fn notice_owner(harness: &InboxHarness) -> Caller {
    Caller::builder()
        .tenant_id(harness.tenant.to_string())
        .person_id(harness.person.to_string())
        .agent(None)
        .agent_sign_in_id(None)
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .build()
}

#[expect(
    clippy::too_many_lines,
    reason = "one space removal and retained org ending with public event readback"
)]
async fn produced_removal(harness: &InboxHarness, first: &Event) -> Result<(Event, Event)> {
    let person = notice_owner(harness);
    let spaces = lorebay_core::list_spaces(
        &harness.auth.library,
        &person,
        lorebay_core::PageOptions::new(None, None, PageSizes::default())?,
        None,
    )
    .await?;
    let lorebay_core::ListedSpace::Member(space) = &spaces.items[0] else {
        anyhow::bail!("expected a membership");
    };
    let agent = first.refs.outermost.as_ref().context("named agent")?.id;
    let history = request(
        &harness.auth,
        Method::GET,
        &format!("/namespaces/team/agents/{agent}"),
        Value::Null,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(history["state"], "needs-sign-in");

    lorebay_core::remove_agent(
        &harness.auth.library,
        &person,
        &space.id,
        &agent.to_string(),
        true,
    )
    .await?;
    let event = until(async || {
        Ok(read_events(
            harness.auth.database.connection(),
            Position::default(),
            1000,
        )
        .await?
        .into_iter()
        .find(|event| {
            event.tenant_id == Some(harness.tenant) && event.kind == "agent.removed_from_space"
        }))
    })
    .await?;
    let facts = moment_facts(
        harness.auth.database.connection(),
        &FactsReader::Audit {
            tenant_id: harness.tenant,
        },
        &[event.id],
    )
    .await?;
    assert_eq!(
        facts
            .get(&event.id)
            .and_then(|names| names.get(&agent))
            .map(String::as_str),
        Some("Renamed after the notice")
    );
    harness.remove_sponsor().await?;
    let retained = until(async || {
        Ok(read_events(
            harness.auth.database.connection(),
            Position::default(),
            1000,
        )
        .await?
        .into_iter()
        .find(|event| {
            event.tenant_id == Some(harness.tenant) && event.kind == "agent.disconnected"
        }))
    })
    .await?;
    Ok((event, retained))
}

async fn create_connection(auth: &AuthState) -> Result<(String, Value, String, String)> {
    let registered = request(auth, Method::POST, "/oauth/register", json!({"client_name":"Workbench","redirect_uris":["http://127.0.0.1:49152/callback"],"token_endpoint_auth_method":"none"}), StatusCode::CREATED).await?;
    let team_id = auth.org_tenant.get().context("missing team tenant")?;
    let authorized = request(auth, Method::POST, "/namespaces/team/sign-ins", json!({"request":{"client_id":registered["client_id"],"redirect_uri":"http://127.0.0.1:49152/callback","response_type":"code","code_challenge":"E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM","code_challenge_method":"S256","resource":format!("http://localhost:8080/mcp/team/{team_id}")},"decision":"connect","posts":false}), StatusCode::CREATED).await?;
    let redirect = Url::parse(
        authorized["redirect"]
            .as_str()
            .context("authorization redirect")?,
    )?;
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .context("authorization code")?
        .1
        .into_owned();
    let tokens = request(auth, Method::POST, "/oauth/token", json!({"grant_type":"authorization_code","client_id":registered["client_id"],"redirect_uri":"http://127.0.0.1:49152/callback","code":code,"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"}), StatusCode::OK).await?;
    let connections = request(
        auth,
        Method::GET,
        "/namespaces/team/sign-ins",
        Value::Null,
        StatusCode::OK,
    )
    .await?;
    Ok((
        connections["items"]
            .as_array()
            .context("connections")?
            .iter()
            .find(|row| row["client_id"] == registered["client_id"])
            .context("new connection")?["id"]
            .as_str()
            .context("connection ID")?
            .into(),
        tokens,
        registered["client_id"]
            .as_str()
            .context("client ID")?
            .into(),
        code,
    ))
}

#[expect(
    clippy::too_many_lines,
    reason = "one clock-driven unused, return, reuse and zero-agent ending scenario"
)]
async fn produce_lifecycle(
    harness: &mut InboxHarness,
    (created, tokens, client): (&Event, Value, String),
) -> Result<Vec<Event>> {
    let at = created.occurred_at;
    let clock = Arc::new(TestClock::new(at));
    harness.auth.clock = clock.clone();
    harness.auth.agent_timers = AgentSignInTimers {
        unused: Duration::from_secs(1),
        disconnect: Duration::from_secs(20),
        ended_shown_for: Duration::from_secs(30 * 86_400),
    };
    let (zero, _, _, _) = create_connection(&harness.auth).await?;
    let clean = async || {
        remove_expired_credentials(
            &harness.auth.database,
            &harness.auth.library,
            harness.auth.clock.as_ref(),
            &harness.auth.settings,
            &harness.auth.agent_timers,
        )
        .await
    };
    clock.set(at + TimeDelta::seconds(1));
    clean().await?;
    clock.set(at + TimeDelta::seconds(3));
    request(&harness.auth, Method::POST, "/oauth/token", json!({"grant_type":"refresh_token","client_id":client,"refresh_token":tokens["refresh_token"]}), StatusCode::OK).await?;
    clock.set(at + TimeDelta::seconds(4));
    clean().await?;
    clock.set(at + TimeDelta::seconds(14));
    for _ in 0..2 {
        request(&harness.auth, Method::POST, "/oauth/token", json!({"grant_type":"refresh_token","client_id":client,"refresh_token":tokens["refresh_token"]}), StatusCode::BAD_REQUEST).await?;
    }
    clock.set(at + TimeDelta::seconds(20));
    clean().await?;
    clean().await?;
    let zero: uuid::Uuid = zero.parse()?;
    let events = until(async || {
        let events = read_events(
            harness.auth.database.connection(),
            Position::default(),
            1000,
        )
        .await?
        .into_iter()
        .filter(|event| {
            event.tenant_id == Some(harness.tenant)
                && matches!(
                    event.kind.as_str(),
                    "agent_sign_in.created"
                        | "agent_sign_in.unused"
                        | "agent_sign_in.credential_reused"
                        | "agent_sign_in.disconnected"
                )
        })
        .collect::<Vec<_>>();
        let complete = events.iter().any(|event| {
            event.kind == "agent_sign_in.disconnected"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id == zero)
        });
        Ok(complete.then_some(events))
    })
    .await?;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "agent_sign_in.unused")
            .count(),
        3
    );
    assert_credential_reused(&events, harness.person);
    let ended = events
        .iter()
        .find(|event| {
            event.kind == "agent_sign_in.disconnected"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id == zero)
        })
        .context("zero-agent connection end notice")?;
    assert_eq!(ended.metadata["agents"], json!([]));
    assert!(ended.recipients.is_empty());
    assert!(ended.actor.is_none());
    Ok(events)
}

async fn request(
    auth: &AuthState,
    method: Method,
    path: &str,
    body: Value,
    expected: StatusCode,
) -> Result<Value> {
    request_as(auth, (method, path), (body, expected), "password:alice").await
}

async fn request_as(
    auth: &AuthState,
    (method, path): (Method, &str),
    (body, expected): (Value, StatusCode),
    bearer: &str,
) -> Result<Value> {
    request_with_key(auth, (method, path), (body, expected), bearer, None).await
}

async fn request_with_key(
    auth: &AuthState,
    (method, path): (Method, &str),
    (body, expected): (Value, StatusCode),
    bearer: &str,
    idempotency_key: Option<&str>,
) -> Result<Value> {
    let form = path == "/oauth/token";
    let body = if form {
        let values: BTreeMap<String, String> = serde_json::from_value(body)?;
        url::form_urlencoded::Serializer::new(String::new())
            .extend_pairs(values)
            .finish()
    } else {
        body.to_string()
    };
    let mut builder = Request::builder()
        .method(method)
        .uri(path)
        .extension(ListenerKind::Internal)
        .extension(SocketAddr::from(([127, 0, 0, 1], 12345)))
        .extension(ClientIp([127, 0, 0, 1].into()))
        .header("authorization", format!("Bearer {bearer}"))
        .header(
            "Lorebay-Device",
            "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
        )
        .header(
            "content-type",
            if form {
                "application/x-www-form-urlencoded"
            } else {
                "application/json"
            },
        );
    if let Some(key) = idempotency_key {
        builder = builder.header("Idempotency-Key", key);
    }
    let request = builder.body(Body::from(body))?;
    let response = lorebay_auth::routes::<AuthState>()
        .merge(lorebay_auth::oauth_routes(auth))
        .merge(lorebay_auth::session_routes())
        .route("/me/sessions", lorebay_auth::create_session_route())
        .merge(lorebay_auth::consent_request_routes().route(
            "/namespaces/{namespace}/sign-ins",
            lorebay_auth::consent_decision_route(),
        ))
        .with_state(auth.clone())
        .oneshot(request)
        .await?;
    let status = response.status();
    let body = to_bytes(response.into_body(), 64 * 1024).await?;
    assert_eq!(status, expected, "{}", String::from_utf8_lossy(&body));
    Ok(serde_json::from_slice(&body)?)
}

struct KeepAudit;

impl lorebay_audit::AuditGate for KeepAudit {
    fn records<'a>(
        &'a self,
        _connection: &'a sea_orm::DatabaseExecutor<'a>,
        _tenant: uuid::Uuid,
        _at: chrono::DateTime<chrono::Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async { Ok(true) })
    }
}

async fn audit_notices(db: &TestDatabase, events: &[Event]) -> Result<()> {
    let mut kinds = lorebay_core::event_kinds();
    kinds.extend(lorebay_auth::event_kinds());
    let consumer = lorebay_audit::AuditConsumer::new(Arc::new(KeepAudit), kinds);
    let read = consumer.read(&db.database, events).await?;
    for event in events {
        for _ in 0..2 {
            db.database
                .write(async |tx| {
                    consumer
                        .apply(tx, event, &read, None)
                        .await
                        .map_err(io::Error::other)
                })
                .await?;
        }
    }
    let tenant = events[0].tenant_id.context("notice tenant")?;
    let entries = lorebay_audit::list_audit_entries(
        db.database.connection(),
        &lorebay_audit::AuditQuery::builder()
            .tenant_id(tenant)
            .limit(100_u64)
            .build(),
    )
    .await?
    .items;
    assert_eq!(entries.len(), events.len());
    for event in events {
        let entry = entries
            .iter()
            .find(|row| row.event_id == event.id)
            .context("Auth audit entry")?;
        let by = event.actor.as_ref();
        assert_eq!(entry.actor_agent_id, by.and_then(|by| by.agent_id));
        assert_eq!(entry.actor_sign_in_id, by.and_then(|by| by.sign_in_id));
        assert_eq!(entry.actor_person_id, by.map(|by| by.person_id));
        assert_eq!(
            entry.target_id,
            event.refs.record.as_ref().map(|record| record.id)
        );
        assert_eq!(entry.occurred_at, event.occurred_at);
        if let Some(tool) = entry.codes.get("tool") {
            assert_eq!(event.kind, "agent_sign_in.unused");
            assert!(lorebay_core::JOIN_PROMPT_TOOLS.contains(&tool.as_str()));
        }
        assert!(!entry.codes.contains_key("agent_name"));
    }
    Ok(())
}

struct ManageAgents;

impl lorebay_core::CallerPolicy for ManageAgents {
    fn permissions<'a>(
        &'a self,
        tx: &'a sea_orm::DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        Box::pin(async move {
            let mut permissions = lorebay_core::AllowAll.permissions(tx, caller).await?;
            permissions.push("manage_agents".into());
            Ok(permissions)
        })
    }
    fn allow<'a>(
        &'a self,
        tx: &'a sea_orm::DatabaseTransaction,
        call: &'a lorebay_core::CallContext<'a>,
    ) -> BoxFuture<'a, Result<lorebay_core::Allowance>> {
        lorebay_core::AllowAll.allow(tx, call)
    }
}

pub(super) async fn check_admission_events(db: &TestDatabase) -> Result<()> {
    let mut harness = InboxHarness::with_policy(db, Arc::new(ManageAgents)).await?;
    let space = harness.space("alice").await?;
    let (own, other, agent_space) = admission_sources(&harness, &space.to_string()).await?;
    let terminal = disconnect_sources(&harness, &own, &other).await?;
    let events = until(async || {
        let events = read_events(db.database.connection(), Position::START, 1000)
            .await?
            .into_iter()
            .filter(|event| event.tenant_id == Some(harness.tenant) && agent_event(event))
            .collect::<Vec<_>>();
        let visible = events.iter().any(|event| {
            event.kind == "agent_sign_in.credential_reused"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id.to_string() == terminal)
        });
        Ok(visible.then_some(events))
    })
    .await?;
    assert_emitter_counts(&events);
    assert_credential_reused(&events, harness.person);
    assert_admission_channels(&harness, &events, (&own, &other))?;
    let bob = lorebay_core::people_in_tenant(db.database.connection(), &harness.tenant.to_string())
        .await?
        .into_iter()
        .find(|person| person.username == "bob")
        .context("disconnecting Bob")?
        .id
        .parse()?;
    assert_agent_space_exits(
        &events,
        [space, agent_space],
        [own.parse()?, other.parse()?],
        [harness.person, bob],
    )?;
    audit_notices(db, &events).await?;
    assert_event_names(&harness, &events, bob).await?;
    agent_inbox(db, &harness, &events).await?;
    sponsor_self_departure(db, &mut harness).await
}

async fn sponsor_self_departure(db: &TestDatabase, harness: &mut InboxHarness) -> Result<()> {
    let (_, zero, _, _) = create_connection(&harness.auth).await?;
    harness.auth.people_source = lorebay_auth::PeopleSource::Accounts;
    request_as(
        &harness.auth,
        (
            Method::DELETE,
            &format!("/namespaces/team/people/{}", harness.person),
        ),
        (json!({"confirm":true}), StatusCode::OK),
        "password:alice",
    )
    .await?;
    let refused = request_as(
        &harness.auth,
        (Method::GET, "/namespaces/team/session-start"),
        (Value::Null, StatusCode::UNAUTHORIZED),
        zero["access_token"]
            .as_str()
            .context("zero-agent access token")?,
    )
    .await?;
    assert_eq!(refused["code"], "agent_sign_in.ended");
    assert_eq!(
        refused["detail"],
        "alice left Team. This tool can't work there now; a Server admin can add alice back."
    );
    let ended = until(async || {
        let events = read_events(db.database.connection(), Position::START, 1000)
            .await?
            .into_iter()
            .filter(|event| {
                event.tenant_id == Some(harness.tenant) && event.kind == "agent.disconnected"
            })
            .collect::<Vec<_>>();
        let visible = events
            .iter()
            .any(|event| event.metadata["reason"] == "left");
        Ok(visible.then_some(events))
    })
    .await?;
    assert_eq!(
        ended.len(),
        3,
        "a departing sponsor also disconnects its remaining named agent"
    );
    let leaving = ended.last().context("sponsor ending")?;
    assert!(
        leaving.recipients.is_empty(),
        "the sponsor gets no receipt for leaving"
    );
    assert_eq!(leaving.metadata["reason"], "left");
    Ok(())
}

async fn join_for_events(
    harness: &InboxHarness,
    space: &str,
    name: &str,
) -> Result<(AgentCaller, lorebay_auth::NamedJoin)> {
    let (connection, _, _, _) = create_connection(&harness.auth).await?;
    let prompt =
        get_space_join_prompt(&harness.auth.library, &notice_owner(harness), space).await?;
    let caller = AgentCaller::builder()
        .tenant_id(harness.tenant.to_string())
        .account_id(harness.account.to_string())
        .person_id(harness.person.to_string())
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .agent_sign_in_id(connection)
        .agent(None)
        .build();
    let joined = join_space(
        &harness.auth,
        &caller,
        JoinSpaceInput::builder()
            .name(name)
            .join_code(prompt.join_code)
            .build(),
        None,
    )
    .await?;
    Ok((caller, joined))
}

#[expect(
    clippy::too_many_lines,
    reason = "one actual join, rename, creation, approval and decline event flow"
)]
async fn admission_sources(
    harness: &InboxHarness,
    space: &str,
) -> Result<(String, String, uuid::Uuid)> {
    let state = &harness.auth.library;
    let owner = notice_owner(harness);
    let browser = request(
        &harness.auth,
        Method::POST,
        "/me/sessions",
        json!({"method":"password", "login":"alice", "password":"test-password"}),
        StatusCode::CREATED,
    )
    .await?;
    let browser = browser["access_token"]
        .as_str()
        .context("browser access token")?;
    let (http_conn, http_tokens, _, _) = create_connection(&harness.auth).await?;
    let http_bearer = http_tokens["access_token"]
        .as_str()
        .context("http join token")?;
    let http_prompt = get_space_join_prompt(state, &owner, space).await?;
    let join_path = format!("/namespaces/team/spaces/{space}/join");
    let join_key = uuid::Uuid::now_v7().to_string();
    let joined = request_with_key(
        &harness.auth,
        (Method::POST, &join_path),
        (
            json!({"name":"Vega","code":http_prompt.join_code}),
            StatusCode::OK,
        ),
        http_bearer,
        Some(&join_key),
    )
    .await?;
    let replayed = request_with_key(
        &harness.auth,
        (Method::POST, &join_path),
        (
            json!({"name":"Vega","code":http_prompt.join_code}),
            StatusCode::OK,
        ),
        http_bearer,
        Some(&join_key),
    )
    .await?;
    assert_eq!(replayed, joined);
    let id = joined["agent"]["id"]
        .as_str()
        .context("Vega HTTP identity")?
        .to_owned();
    let caller = AgentCaller::builder()
        .tenant_id(harness.tenant.to_string())
        .account_id(harness.account.to_string())
        .person_id(harness.person.to_string())
        .tenant_kind(TenantKind::Org)
        .org_role(Some(OrgRole::Member))
        .agent_sign_in_id(http_conn.clone())
        .agent(None)
        .build();
    let prompt = get_space_join_prompt(state, &owner, space).await?;
    let rename_key = uuid::Uuid::now_v7().to_string();
    let renamed = request_with_key(
        &harness.auth,
        (Method::POST, &join_path),
        (
            json!({"name":"Vega renamed","code":prompt.join_code,"rename_of":id}),
            StatusCode::OK,
        ),
        http_bearer,
        Some(&rename_key),
    )
    .await?;
    let rename_replayed = request_with_key(
        &harness.auth,
        (Method::POST, &join_path),
        (
            json!({"name":"Vega renamed","code":prompt.join_code,"rename_of":id}),
            StatusCode::OK,
        ),
        http_bearer,
        Some(&rename_key),
    )
    .await?;
    assert_eq!(renamed["previous_name"], "Vega");
    assert!(rename_replayed.get("previous_name").is_none());
    let mut first = renamed.clone();
    first
        .as_object_mut()
        .context("rename response")?
        .remove("previous_name");
    assert_eq!(rename_replayed, first);
    let named = Caller {
        agent: Some(lorebay_core::AgentIdentity {
            id: id.clone(),
            name: "Vega renamed".into(),
        }),
        agent_sign_in_id: Some(caller.agent_sign_in_id.clone()),
        ..owner.clone()
    };
    let created = lorebay_core::create_space_for_agent(
        state,
        &named,
        lorebay_core::NewSpace::new("Agent board".into(), None)?,
        false,
    )
    .await?;
    state
        .run_write(async |write| {
            lorebay_core::change_space(
                write,
                &owner,
                &created.space.id,
                lorebay_core::SpaceChanges::new(
                    None,
                    None,
                    None,
                    Some(true),
                    Some(lorebay_core::SpaceRole::Viewer),
                )?,
            )
            .await
        })
        .await?;
    let (_, pending) = join_for_events(harness, &created.space.id, "Pending worker").await?;
    assert_eq!(pending.outcome, "waiting");
    assert_eq!(
        pending.status.as_deref(),
        Some("Pending worker waits for an owner or admin of Agent board to OK it.")
    );
    let pending = pending.agent.context("pending worker")?.id;
    let ok = format!("/namespaces/team/agents/{pending}/ok");
    for _ in 0..2 {
        let admitted = request_as(
            &harness.auth,
            (Method::POST, &ok),
            (json!({"space":created.space.id}), StatusCode::OK),
            browser,
        )
        .await?;
        assert_eq!(admitted["agent"]["spaces"][0]["id"], created.space.id);
    }
    let (_, declined) = join_for_events(harness, &created.space.id, "Declined worker").await?;
    let declined = declined.agent.context("declined worker")?.id;
    let declined = request_as(
        &harness.auth,
        (
            Method::POST,
            &format!("/namespaces/team/agents/{declined}/decline"),
        ),
        (json!({"space":created.space.id}), StatusCode::OK),
        browser,
    )
    .await?;
    assert_eq!(declined["outcome"], "done");
    removal_sources(harness, &caller, space, &id).await?;
    lorebay_core::rotate_space_join_code(state, &owner, &created.space.id).await?;
    Ok((id, pending, created.space.id.parse()?))
}

async fn removal_sources(
    harness: &InboxHarness,
    caller: &AgentCaller,
    space: &str,
    id: &str,
) -> Result<()> {
    let state = &harness.auth.library;
    let owner = notice_owner(harness);
    let person =
        lorebay_core::people_in_tenant(harness.auth.database.connection(), &owner.tenant_id)
            .await?
            .into_iter()
            .find(|person| person.username == "bob")
            .context("removing Bob")?;
    let bob = Caller {
        person_id: person.id,
        ..owner.clone()
    };
    lorebay_core::remove_agent_for_sponsor(
        state,
        &bob,
        space,
        lorebay_core::RemoveAgentInput::builder()
            .agent(id)
            .sponsor(Some("alice".into()))
            .confirm(true)
            .build(),
    )
    .await?;
    let prompt = get_space_join_prompt(state, &owner, space).await?;
    join_space(
        &harness.auth,
        caller,
        JoinSpaceInput::builder()
            .name("Vega renamed")
            .join_code(prompt.join_code)
            .build(),
        None,
    )
    .await?;
    lorebay_core::remove_agent(state, &owner, space, id, true).await?;
    Ok(())
}

async fn disconnect_sources(harness: &InboxHarness, own: &str, other: &str) -> Result<String> {
    for (id, bearer, body) in [
        (own, "password:alice", json!({"confirm":true})),
        (
            other,
            "password:bob",
            json!({"confirm":true,"sponsor":"alice"}),
        ),
    ] {
        for _ in 0..2 {
            let result = request_as(
                &harness.auth,
                (
                    Method::POST,
                    &format!("/namespaces/team/agents/{id}/disconnect"),
                ),
                (body.clone(), StatusCode::OK),
                bearer,
            )
            .await?;
            assert_eq!(result["agent"]["state"], "disconnected");
        }
    }
    let (connection, _, client, code) = create_connection(&harness.auth).await?;
    for _ in 0..2 {
        request(&harness.auth,Method::POST,"/oauth/token",json!({"grant_type":"authorization_code","client_id":client,"redirect_uri":"http://127.0.0.1:49152/callback","code":code,"code_verifier":"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"}),StatusCode::BAD_REQUEST).await?;
    }
    let ended = request(
        &harness.auth,
        Method::GET,
        &format!("/namespaces/team/sign-ins/{connection}"),
        Value::Null,
        StatusCode::OK,
    )
    .await?;
    assert_eq!(ended["ending"]["reason"], "code_replayed");
    Ok(connection)
}

fn assert_admission_channels(
    harness: &InboxHarness,
    events: &[Event],
    (vega_id, pending_id): (&str, &str),
) -> Result<()> {
    let http_agent: uuid::Uuid = vega_id.parse()?;
    let pending_agent: uuid::Uuid = pending_id.parse()?;
    let vega_joins: Vec<_> = events
        .iter()
        .filter(|event| {
            event.kind == "member.joined"
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(http_agent)
        })
        .collect();
    assert_eq!(vega_joins.len(), 3);
    let first_http_join = vega_joins[0].actor.as_ref().context("http join actor")?;
    assert_eq!(first_http_join.person_id, harness.person);
    assert!(first_http_join.sign_in_id.is_some());
    assert_eq!(
        first_http_join.channel,
        ActorChannel::WebApi,
        "HTTP space join must record WebApi channel; replays also stay deduplicated"
    );
    let http_sign_in_created = events
        .iter()
        .find(|event| {
            event.kind == "agent_sign_in.created"
                && event.actor.as_ref().and_then(|actor| actor.agent_id) == Some(http_agent)
        })
        .and_then(|event| event.actor.as_ref())
        .context("http sign_in created actor")?;
    assert_eq!(http_sign_in_created.person_id, harness.person);
    assert_eq!(http_sign_in_created.sign_in_id, first_http_join.sign_in_id);
    assert_eq!(http_sign_in_created.channel, ActorChannel::WebApi);
    assert_admission_mcp_and_rename_channels(harness, events, http_agent, pending_agent)?;
    Ok(())
}

fn assert_admission_mcp_and_rename_channels(
    harness: &InboxHarness,
    events: &[Event],
    http_agent: uuid::Uuid,
    pending_agent: uuid::Uuid,
) -> Result<()> {
    let mut http_renames = 0usize;
    let mut mcp_pending_joins = 0usize;
    let mut mcp_creates = 0usize;
    for event in events {
        let Some(actor) = &event.actor else {
            continue;
        };
        if event.kind == "agent.renamed" && actor.agent_id == Some(http_agent) {
            assert_eq!(actor.person_id, harness.person);
            assert!(actor.sign_in_id.is_some());
            assert_eq!(actor.channel, ActorChannel::WebApi);
            http_renames += 1;
        }
        if event.kind == "member.joined" && actor.agent_id == Some(pending_agent) {
            assert_eq!(actor.person_id, harness.person);
            assert!(actor.sign_in_id.is_some());
            assert_eq!(actor.channel, ActorChannel::Mcp);
            mcp_pending_joins += 1;
        }
        if event.kind == "space.created" && actor.agent_id == Some(http_agent) {
            assert_eq!(actor.person_id, harness.person);
            assert!(actor.sign_in_id.is_some());
            assert_eq!(actor.channel, ActorChannel::Mcp);
            mcp_creates += 1;
        }
    }
    assert_eq!(http_renames, 1);
    assert_eq!(mcp_pending_joins, 1);
    assert_eq!(mcp_creates, 1);
    Ok(())
}

fn agent_event(event: &Event) -> bool {
    if event.kind == "space.created" {
        return event
            .actor
            .as_ref()
            .is_some_and(|actor| actor.agent_id.is_some());
    }
    matches!(
        event.kind.as_str(),
        "member.joined"
            | "agent.renamed"
            | "agent.ok_given"
            | "member.changed"
            | "agent.declined"
            | "member.removed"
            | "agent.removed_from_space"
            | "agent.disconnected"
            | "agent_sign_in.created"
            | "agent_sign_in.credential_reused"
            | "agent_sign_in.disconnected"
            | "space.join_code_rotated"
    )
}

fn assert_emitter_counts(events: &[Event]) {
    for (kind, count) in [
        ("member.joined", 5),
        ("agent.renamed", 1),
        ("space.created", 1),
        ("agent.ok_given", 1),
        ("member.changed", 1),
        ("agent.declined", 1),
        ("member.removed", 1),
        ("agent.disconnected", 2),
        ("agent_sign_in.created", 3),
        ("agent_sign_in.credential_reused", 1),
        ("agent_sign_in.disconnected", 2),
        ("space.join_code_rotated", 1),
    ] {
        assert_eq!(
            events.iter().filter(|event| event.kind == kind).count(),
            count,
            "{kind}"
        );
    }
    for event in events.iter().filter(|event| {
        matches!(
            event.kind.as_str(),
            "member.changed" | "member.removed" | "member.joined" | "agent_sign_in.disconnected"
        )
    }) {
        assert!(event.recipients.is_empty(), "{} is audit only", event.kind);
        if event.kind.starts_with("member.") {
            assert_eq!(
                event
                    .refs
                    .record
                    .as_ref()
                    .map(|record| record.kind.as_str()),
                Some("agent")
            );
        }
    }
    let disconnected = events
        .iter()
        .filter(|event| event.kind == "agent.disconnected")
        .collect::<Vec<_>>();
    let actor = disconnected[0].actor.as_ref().map(|actor| actor.person_id);
    assert_eq!(
        disconnected[0].recipients,
        actor.into_iter().collect::<Vec<_>>(),
        "an own disconnect is a moment for the sponsor"
    );
    assert_eq!(
        disconnected[1].recipients.len(),
        1,
        "another actor's disconnect reaches the sponsor"
    );
}

fn assert_credential_reused(events: &[Event], sponsor: uuid::Uuid) {
    let reused: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "agent_sign_in.credential_reused")
        .collect();
    assert_eq!(reused.len(), 1);
    assert_eq!(reused[0].recipients, [sponsor]);
    assert!(reused[0].actor.is_none());
}

#[expect(
    clippy::too_many_lines,
    reason = "one emitter readback checks point-in-time names and actual actors"
)]
async fn assert_event_names(
    harness: &InboxHarness,
    events: &[Event],
    bob: uuid::Uuid,
) -> Result<()> {
    let controls = events
        .iter()
        .filter(|event| event.kind == "agent.disconnected")
        .map(|event| event.actor.as_ref().map(|actor| actor.person_id))
        .collect::<Vec<_>>();
    assert_eq!(controls, [Some(harness.person), Some(bob)]);
    let ids = events.iter().map(|event| event.id).collect::<Vec<_>>();
    let names = moment_facts(
        harness.auth.database.connection(),
        &FactsReader::Audit {
            tenant_id: harness.tenant,
        },
        &ids,
    )
    .await?;
    for event in events {
        let names = names
            .get(&event.id)
            .with_context(|| format!("{} occurrence names", event.kind))?;
        if event.kind != "agent.disconnected" {
            assert!(
                names.contains_key(&harness.tenant),
                "{} keeps the tenant's name",
                event.kind
            );
        }
        if let Some(record) = &event.refs.record {
            assert!(
                names.contains_key(&record.id),
                "{} keeps its target's name",
                event.kind
            );
        }
        if let Some(actor) = &event.actor {
            assert!(
                names.contains_key(&actor.person_id),
                "{} keeps its actor's name",
                event.kind
            );
        }
        if matches!(
            event.kind.as_str(),
            "member.joined"
                | "agent.renamed"
                | "space.created"
                | "agent.ok_given"
                | "member.changed"
                | "agent.declined"
                | "member.removed"
                | "space.join_code_rotated"
        ) {
            assert_eq!(
                event.actor.as_ref().map(|actor| actor.person_id),
                Some(harness.person)
            );
        }
        if matches!(
            event.kind.as_str(),
            "member.joined" | "agent.renamed" | "space.created"
        ) {
            assert!(
                event
                    .actor
                    .as_ref()
                    .and_then(|actor| actor.agent_id)
                    .is_some()
            );
        }
        if event.kind == "agent.renamed" {
            assert!(names.values().any(|name| name == "Vega renamed"));
        }
    }
    Ok(())
}

fn assert_agent_space_exits(
    events: &[Event],
    [direct_space, disconnect_space]: [uuid::Uuid; 2],
    [own, other]: [uuid::Uuid; 2],
    [sponsor, bob]: [uuid::Uuid; 2],
) -> Result<()> {
    let exits: Vec<_> = events
        .iter()
        .filter(|event| event.kind == "agent.removed_from_space")
        .collect();
    let expected = [
        (
            direct_space,
            own,
            bob,
            "agent_removed",
            "active",
            Some(sponsor),
        ),
        (direct_space, own, sponsor, "agent_removed", "pending", None),
        (
            disconnect_space,
            own,
            sponsor,
            "agent_disconnected",
            "active",
            None,
        ),
        (
            disconnect_space,
            other,
            bob,
            "agent_disconnected",
            "active",
            None,
        ),
    ];
    assert_eq!(exits.len(), expected.len());
    for (event, (space, agent, actor, cause, before_state, recipient)) in
        exits.into_iter().zip(expected)
    {
        let record = event.refs.record.as_ref().context("departing agent")?;
        assert_eq!(record.kind, "agent");
        assert_eq!(record.id, agent);
        assert_eq!(event.refs.space_id, Some(space));
        assert_eq!(
            event.actor.as_ref().map(|actor| actor.person_id),
            Some(actor)
        );
        assert_eq!(event.metadata["cause"], cause);
        assert_eq!(event.metadata["before_state"], before_state);
        assert_eq!(event.recipients, recipient.as_slice());
    }
    Ok(())
}

#[expect(
    clippy::too_many_lines,
    reason = "one duplicate-consumption flow with inbox and email-intent readback"
)]
async fn agent_inbox(db: &TestDatabase, harness: &InboxHarness, events: &[Event]) -> Result<()> {
    let names = moment_facts(
        db.database.connection(),
        &FactsReader::Audit {
            tenant_id: harness.tenant,
        },
        &events.iter().map(|event| event.id).collect::<Vec<_>>(),
    )
    .await?;
    let mut directory = Directory {
        accounts: HashMap::from([(harness.person, harness.account)]),
        database: Some(db.database.clone()),
        ..Directory::default()
    };
    for event in events {
        directory.current.insert(
            (harness.account, event.id),
            CurrentNotification::Ready(
                NotificationFacts::builder()
                    .names(values(names.get(&event.id).cloned().unwrap_or_default()))
                    .build(),
            ),
        );
    }
    let clock = Arc::new(TestClock::new(
        events.last().context("last emitted event")?.occurred_at + TimeDelta::seconds(1),
    ));
    let consumer = email_consumer(
        core_types(),
        directory,
        Arc::new(InProcessLiveBus::new(100)),
        clock,
        vec![
            EmailClass::Security,
            EmailClass::Transactional,
            EmailClass::Activity,
        ],
    )?;
    let read = consumer.read(&db.database, events).await?;
    for event in events {
        for _ in 0..2 {
            commit_part(&db.database, &consumer, event, &read, None).await?;
        }
    }
    let rows = list_inbox(
        db.database.connection(),
        &inbox_query(harness.account, harness.tenant, 100),
    )
    .await?;
    assert_eq!(
        rows.iter()
            .filter(|row| row.type_key == "agents.disconnected")
            .count(),
        1,
        "only a disconnect someone else made is news to the sponsor"
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.type_key == "agents.removed_from_space")
            .count(),
        1
    );
    assert_eq!(
        rows.iter()
            .filter(|row| row.type_key == "agents.new_sign_in")
            .count(),
        3
    );
    let cut_off: Vec<_> = rows
        .iter()
        .filter(|row| row.type_key == "agents.sign_in_cut_off")
        .collect();
    assert_eq!(cut_off.len(), 1);
    assert_eq!(
        (cut_off[0].kind.as_deref(), cut_off[0].agent_id),
        (Some("security"), None)
    );
    assert!(!rows.iter().any(|row| matches!(
        row.type_key.as_str(),
        "spaces.removed" | "spaces.role_changed" | "agents.declined" | "agents.ok_given"
    )));
    assert_eq!(
        list_deliveries(db.database.connection(), harness.account)
            .await?
            .len(),
        4,
        "new sign-ins and a cut-off sign-in create email intents"
    );
    Ok(())
}
