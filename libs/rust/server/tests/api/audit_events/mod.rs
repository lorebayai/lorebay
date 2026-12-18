mod export;
mod list;
mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use axum::Extension;
use lorebay_core::{NewTenant, TenantDetails, TenantKind};
use lorebay_http::ListenerKind;
use sea_orm::sea_query::LockType;
use serde_json::json;
use tokio::net::TcpListener;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::auth_boundary::{hold_row, mounted_body};
use crate::helpers::{Commit, Records, browser_session, json_call, observed_library};
use crate::listeners::serve;

use self::export::{
    assert_csv_negotiation_and_guards, assert_csv_stream_and_cells, assert_demoted_export_refused,
    assert_interrupted_export_records,
};
use self::list::{
    assert_actor_variants_and_nulls, assert_deleted_task_and_file_names, assert_filters_and_bounds,
    assert_host_named_reader, assert_pagination_and_binding, assert_paused_read_and_hidden_move,
    assert_removed_person_history, assert_targets_and_links,
};
use self::support::{
    AuditedWorld, ExpectedEvents, HostSetupIds, WEB_BASE, connect_agent, create_knowledge,
    create_space, create_task, delete_knowledge, json_get, personal_namespace_slug,
    propose_knowledge, raw_get, resolve_caller_for_token, seed_host_records, start_audited_server,
    start_audited_server_with_tenants, stop_server, upload_task_file, wait_for_events,
    wait_for_hidden_events, wait_for_items,
};
use crate::helpers::users_file_builder;

#[tokio::test]
async fn list_audit_events_returns_filtered_pages_for_admin() {
    let mut world = start_audited_server().await;
    let expected = seed_filtered_world(&world).await;

    wait_for_events(world.internal, &world.alice, &expected).await;
    let first_page = wait_for_hidden_events(world.internal, &world.alice, 2).await;
    assert_actor_variants_and_nulls(&first_page, &expected);
    assert_targets_and_links(&first_page, &expected, WEB_BASE);
    assert_filters_and_bounds(&world, &expected, &first_page).await;
    assert_pagination_and_binding(&world, &first_page).await;
    assert_deleted_task_and_file_names(&world, &expected).await;
    assert_removed_person_history(&mut world, &expected).await;
    assert_paused_read_and_hidden_move(&world, &expected).await;
    assert_host_named_reader(world.internal, &world.bob, &world.policy).await;

    world.shutdown().await;
}

async fn seed_filtered_world(world: &AuditedWorld) -> ExpectedEvents {
    let (visible_slug, shared_slug, shared_knowledge_key) = seed_spaces_and_knowledge(world).await;
    let (public, internal) = (world.public, world.internal);
    let alice_agent = connect_agent((public, internal), "alice", &visible_slug, "Scout").await;
    let carol_agent = connect_agent((public, internal), "carol", &visible_slug, "CarolBot").await;
    let alice_task = create_task(public, &alice_agent, &visible_slug, "Agent task").await;
    let task_id = alice_task["task_id"].as_str().unwrap();
    let uploaded_file = upload_task_file(
        public,
        &alice_agent,
        (&visible_slug, task_id),
        ("task-note.txt", "Task file content"),
    )
    .await;
    let direct_file_task =
        create_task(public, &alice_agent, &visible_slug, "Direct File Task").await;
    let direct_file = upload_task_file(
        public,
        &alice_agent,
        (&visible_slug, direct_file_task["task_id"].as_str().unwrap()),
        ("direct-file.txt", "Direct file content"),
    )
    .await;
    create_task(public, &carol_agent, &visible_slug, "Carol task").await;
    let created_request = propose_knowledge(public, &alice_agent, task_id).await;
    let host_ids = seed_host_records(
        world,
        HostSetupIds {
            space_slug: visible_slug.clone(),
            carol_id: world.carol_id.clone(),
        },
    )
    .await;
    ExpectedEvents {
        alice_id: world.alice_id.clone(),
        bob_id: world.bob_id.clone(),
        carol_id: world.carol_id.clone(),
        carol_token: world.carol.clone(),
        visible_slug,
        shared_slug,
        shared_knowledge_key,
        alice_task,
        direct_file_task,
        uploaded_file,
        direct_file,
        created_request,
        host_ids,
    }
}

async fn seed_spaces_and_knowledge(world: &AuditedWorld) -> (String, String, String) {
    let (alice, bob, carol, public) = (&world.alice, &world.bob, &world.carol, world.public);
    let visible_slug = create_space(public, alice, "Visible Space").await["slug"]
        .as_str()
        .unwrap()
        .to_owned();
    let shared_slug = create_space(public, bob, "Shared Policy Space").await["slug"]
        .as_str()
        .unwrap()
        .to_owned();
    let hidden_slug = create_space(public, bob, "Hidden Space").await["slug"]
        .as_str()
        .unwrap()
        .to_owned();
    support::add_space_member(public, bob, &shared_slug, "alice", "contributor").await;
    let shared_knowledge = create_knowledge(public, bob, &shared_slug, "Before Removal Name").await;
    create_knowledge(public, alice, &visible_slug, "Alice Guide").await;
    create_knowledge(public, bob, &hidden_slug, "Secret Guide").await;
    let deleted = create_knowledge(public, alice, &visible_slug, "Deleted Guide").await;
    delete_knowledge(
        public,
        alice,
        &visible_slug,
        deleted["key"].as_str().unwrap(),
    )
    .await;
    support::add_space_member(public, alice, &visible_slug, "carol", "admin").await;
    create_knowledge(public, carol, &visible_slug, "Carol Note").await;
    (
        visible_slug,
        shared_slug,
        shared_knowledge["key"].as_str().unwrap().to_owned(),
    )
}

#[tokio::test]
async fn list_audit_events_reads_history_when_audit_is_off() {
    let mut world = start_audited_server().await;
    create_space(world.public, &world.alice, "Recorded").await;
    let before_off = wait_for_items(
        world.internal,
        &world.alice,
        "/v1/namespaces/team/audit-events?kind=space.created",
        1,
    )
    .await;
    assert_eq!(before_off["items"].as_array().unwrap().len(), 1);
    stop_server(world.serving.take().unwrap()).await;

    world.fixture.config.audit = false;
    let (serving, (public, internal, _)) =
        serve(users_file_builder(world.fixture.config.clone())).await;
    world.serving = Some(serving);
    world.public = public.unwrap();
    world.internal = internal;

    create_space(world.public, &world.alice, "Unrecorded").await;
    let csv_res = raw_get(
        internal,
        "/v1/namespaces/team/audit-events",
        &world.alice,
        "Accept: text/csv\r\n",
    )
    .await;
    assert!(csv_res.starts_with("HTTP/1.1 200 OK"), "{csv_res}");
    assert!(csv_res.contains("Recorded"));
    assert!(!csv_res.contains("Unrecorded"));

    sleep(Duration::from_secs(3)).await;
    let after_off = json_get(internal, "/v1/namespaces/team/audit-events", &world.alice).await;
    let items = after_off["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["target"]["name"] == "Recorded")
    );
    assert!(
        !items
            .iter()
            .any(|item| item["target"]["name"] == "Unrecorded")
    );
    assert!(
        !items
            .iter()
            .any(|item| item["kind"] == "audit_log.exported")
    );

    world.shutdown().await;
}

#[tokio::test]
async fn list_audit_events_refuses_unauthorized_and_invalid_ranges() {
    let world = start_audited_server().await;
    let space = create_space(world.public, &world.alice, "Auth Check").await;
    let slug = space["slug"].as_str().unwrap();
    let agent_token =
        connect_agent((world.public, world.internal), "alice", slug, "BlockedBot").await;

    assert_role_and_scope_refusals(&world, &agent_token).await;
    assert_validation_and_policy_refusals(&world).await;

    world.shutdown().await;
}

#[tokio::test]
async fn list_audit_events_refuses_another_orgs_log() {
    let other_org = NewTenant::builder()
        .kind(TenantKind::Org)
        .creator_account_id(None)
        .id(Uuid::now_v7().to_string())
        .details(
            TenantDetails::new("Other".into(), "other".to_owned().try_into().unwrap()).unwrap(),
        )
        .creator_person_id(Some(Uuid::now_v7().to_string()))
        .build();
    let world = start_audited_server_with_tenants(vec![other_org]).await;

    for accept in ["", "Accept: text/csv\r\n"] {
        let raw = raw_get(
            world.internal,
            "/v1/namespaces/other/audit-events",
            &world.alice,
            accept,
        )
        .await;
        let refusal = mounted_body(&raw, 404);
        assert_eq!(refusal["code"], "not_found.generic", "{refusal}");
        assert_eq!(refusal["exit_code"], 4, "{refusal}");
        assert_eq!(
            refusal["detail"], "It doesn't exist or you don't have access.",
            "{refusal}"
        );
    }

    world.shutdown().await;
}

#[tokio::test]
async fn export_audit_events_csv_streams_filtered_view_and_records_export() {
    let world = start_audited_server().await;
    let visible = create_space(world.public, &world.alice, "Quoted, \"Space\"\nName").await;
    let visible_slug = visible["slug"].as_str().unwrap();
    let (live_task, batch_ids, host_ids) = seed_csv_world(&world, visible_slug).await;
    wait_for_export_ready(&world).await;

    let dave_before = resolve_caller_for_token(&world, &world.dave).await;
    assert_csv_negotiation_and_guards(&world).await;
    assert_csv_stream_and_cells(
        &world,
        &live_task,
        visible_slug,
        &batch_ids,
        &host_ids.short_link_events,
    )
    .await;
    assert_interrupted_export_records(&world, visible_slug).await;
    assert_demoted_export_refused(&world, &dave_before).await;

    world.shutdown().await;
}

#[tokio::test]
async fn export_audit_events_obeys_host_commit_boundary() {
    let world = start_audited_server().await;
    create_space(world.public, &world.alice, "Commit Boundary").await;
    for (commit, status) in [(Commit::Fail, 500), (Commit::Save, 200)] {
        let records = Records::default();
        let mut auth = world.auth.clone();
        auth.library = observed_library(
            &world.fixture,
            &auth.database,
            records.clone(),
            commit,
            world.web_caller.clone(),
        )
        .await
        .unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let serving = tokio::spawn(async move {
            axum::serve(
                listener,
                lorebay_audit::routes()
                    .with_state(auth)
                    .layer(Extension(ListenerKind::Internal)),
            )
            .await?;
            Ok(())
        });
        let response = raw_get(
            address,
            "/namespaces/team/audit-events",
            &world.alice,
            "Accept: text/csv\r\n",
        )
        .await;
        if status == 500 {
            let problem = mounted_body(&response, 500);
            assert_eq!(problem["code"], "server.internal");
            assert!(!response.contains("text/csv"), "{response}");
            assert!(records.lock().unwrap().is_empty());
            assert_no_export_recorded_after_refusal(&world).await;
        } else {
            assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
            assert_eq!(records.lock().unwrap().len(), 1);
            support::wait_for_export_count_until(
                world.internal,
                &world.alice,
                1,
                Instant::now() + support::EXPORT_TIMEOUT,
            )
            .await;
        }
        stop_server(serving).await;
    }
    world.shutdown().await;
}

async fn seed_csv_world(
    world: &AuditedWorld,
    visible_slug: &str,
) -> (serde_json::Value, Vec<String>, support::HostEventIds) {
    let (alice, bob) = (&world.alice, &world.bob);
    for (path, name) in [
        ("CSV Entry 1", "=CSV Entry 1"),
        ("CSV Entry 2", "-CSV Entry 2"),
    ] {
        json_call(
            world.public,
            (
                "POST",
                &format!("/api/v1/namespaces/team/spaces/{visible_slug}/knowledge"),
            ),
            alice,
            json!({"path": path, "name": name, "summary": "summary", "content": "body"}),
            201,
        )
        .await;
    }
    let agent = connect_agent(
        (world.public, world.internal),
        "alice",
        visible_slug,
        "CsvBot",
    )
    .await;
    let live_task = create_task(world.public, &agent, visible_slug, "CSV Live Task").await;
    let hidden = create_space(world.public, bob, "CSV Hidden").await;
    create_knowledge(
        world.public,
        bob,
        hidden["slug"].as_str().unwrap(),
        "Secret",
    )
    .await;
    let batch_ids = support::seed_csv_batch_events(world, visible_slug, 102).await;
    let host_ids = seed_host_records(
        world,
        HostSetupIds {
            space_slug: visible_slug.to_owned(),
            carol_id: world.carol_id.clone(),
        },
    )
    .await;
    (live_task, batch_ids, host_ids)
}

async fn wait_for_export_ready(world: &AuditedWorld) {
    for (url, min_items) in [
        (
            "/v1/namespaces/team/audit-events?kind=task.checkpoint_added&limit=100",
            100,
        ),
        ("/v1/namespaces/team/audit-events?kind=task.started", 1),
        ("/v1/namespaces/team/audit-events?kind=space.changed", 7),
    ] {
        wait_for_items(world.internal, &world.alice, url, min_items).await;
    }
    wait_for_hidden_events(world.internal, &world.alice, 2).await;
}

async fn assert_role_and_scope_refusals(world: &AuditedWorld, agent_token: &str) {
    let browser = browser_session(world.internal, "alice").await;
    let personal_slug = personal_namespace_slug(world.internal, &browser).await;
    let personal_path = format!("/v1/namespaces/{personal_slug}/audit-events");
    let cases = [
        (
            "/v1/namespaces/team/audit-events",
            world.bob.as_str(),
            403,
            "access.role_not_allowed",
            1_i64,
            Some("Only organization admins can read the audit log."),
        ),
        (
            personal_path.as_str(),
            browser.as_str(),
            403,
            "access.role_not_allowed",
            1_i64,
            Some("Only organization admins can read the audit log."),
        ),
        (
            "/v1/namespaces/team/audit-events",
            agent_token,
            403,
            "caller.person_only",
            1_i64,
            None,
        ),
        (
            "/v1/namespaces/unknown/audit-events",
            world.alice.as_str(),
            404,
            "not_found.generic",
            4_i64,
            Some("It doesn't exist or you don't have access."),
        ),
    ];
    for (path, token, status, code, exit_code, detail) in cases {
        let body = support::problem_get(world.internal, path, token, status).await;
        assert_eq!(body["code"], code, "{path}: {body}");
        assert_eq!(body["exit_code"], exit_code, "{path}: {body}");
        if let Some(detail) = detail {
            assert_eq!(body["detail"], detail, "{path}: {body}");
        }
    }
}

async fn assert_validation_and_policy_refusals(world: &AuditedWorld) {
    let validation_cases = [
        "/v1/namespaces/team/audit-events?from=2026-12-14T00:00:02.000Z&to=2026-12-14T00:00:01.000Z",
        "/v1/namespaces/team/audit-events?actor=bots",
        "/v1/namespaces/team/audit-events?cursor=not-a-cursor",
        "/v1/namespaces/team/audit-events?from=2026-12-14",
    ];
    for path in validation_cases {
        let body = support::problem_get(world.internal, path, &world.alice, 422).await;
        assert_eq!(body["code"], "validation.failed", "{path}: {body}");
        assert_eq!(body["exit_code"], 2, "{path}: {body}");
    }

    assert_policy_refusals(world).await;

    let ignored = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?ignored_param=1",
        &world.alice,
    )
    .await;
    assert!(ignored["items"].is_array());
}

async fn assert_policy_refusals(world: &AuditedWorld) {
    let lock_tx = if world.fixture.postgres.is_some() {
        Some(
            hold_row(
                world.auth.database.connection(),
                "space_tenant",
                ("id", Uuid::parse_str(&world.tenant_id).unwrap()),
                LockType::Update,
            )
            .await
            .unwrap(),
        )
    } else {
        None
    };
    world.policy.refuse_reads.store(true, Ordering::SeqCst);
    for accept in ["", "Accept: text/csv\r\n"] {
        let refused_raw = timeout(
            Duration::from_secs(3),
            raw_get(
                world.internal,
                "/v1/namespaces/team/audit-events",
                &world.alice,
                accept,
            ),
        )
        .await
        .expect("policy refusal must refuse before waiting on database locks");
        let refused = mounted_body(&refused_raw, 403);
        assert_eq!(refused["code"], "test.audit_refused");
        assert_eq!(refused["exit_code"], 1);
        assert_eq!(refused["detail"], "This audit log read is refused.");

        for foreign_slug in ["unknown", "bob"] {
            let foreign_raw = raw_get(
                world.internal,
                &format!("/v1/namespaces/{foreign_slug}/audit-events"),
                &world.alice,
                accept,
            )
            .await;
            let foreign = mounted_body(&foreign_raw, 404);
            assert_eq!(foreign["code"], "not_found.generic", "{foreign}");
            assert_eq!(foreign["exit_code"], 4, "{foreign}");
        }
    }
    world.policy.refuse_reads.store(false, Ordering::SeqCst);
    if let Some(tx) = lock_tx {
        tx.rollback().await.unwrap();
    }

    assert_no_export_recorded_after_refusal(world).await;
}

async fn assert_no_export_recorded_after_refusal(world: &AuditedWorld) {
    create_space(world.public, &world.alice, "Witness After CSV Refusal").await;
    wait_for_items(
        world.internal,
        &world.alice,
        "/v1/namespaces/team/audit-events?kind=space.created&limit=10",
        2,
    )
    .await;
    let exports = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?kind=audit_log.exported&limit=50",
        &world.alice,
    )
    .await;
    assert!(
        exports["items"].as_array().unwrap().is_empty(),
        "refused CSV must not record audit_log.exported: {exports}"
    );
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one request pipeline scenario includes real asks and public readback"
)]
async fn request_audit_keeps_decision_facts_and_omits_private_words() {
    let world = start_audited_server().await;
    create_space(world.public, &world.alice, "Requests").await;
    support::add_space_member(world.public, &world.alice, "requests", "bob", "contributor").await;
    let agent = connect_agent((world.public, world.internal), "alice", "requests", "Asker").await;
    let base = "/api/v1/namespaces/team/spaces/requests";
    let q = json_call(
        world.public,
        ("POST", &format!("{base}/requests/ask")),
        &agent,
        json!({"to":world.bob_id,"question":"Private question words", "options":[{"label":"Private option label"}]}),
        201,
    )
    .await;
    let browser = browser_session(world.internal, "bob").await;
    let answer_path = format!(
        "/v1/namespaces/team/spaces/requests/requests/{}/answer",
        q["id"].as_str().unwrap()
    );
    let held = json_call(
        world.internal,
        ("POST", &answer_path),
        &browser,
        json!({"option":q["words"]["options"][0]["id"],"hold":true}),
        200,
    )
    .await;
    assert_eq!(held["hold"]["state"], "held");
    json_call(
        world.internal,
        ("POST", &answer_path),
        &browser,
        json!({"undo":true}),
        200,
    )
    .await;
    json_call(
        world.public,
        (
            "POST",
            &format!("{base}/requests/{}/answer", q["id"].as_str().unwrap()),
        ),
        &world.bob,
        json!({"text":"Private written answer"}),
        200,
    )
    .await;
    let approval = json_call(world.public, ("POST", &format!("{base}/requests/ask-approval")), &agent, json!({"to":world.bob_id,"action":"Private approval action", "values":[{"name":"Private value name","value":"Private approval value"}]}), 201).await;
    json_call(
        world.public,
        (
            "POST",
            &format!(
                "{base}/requests/{}/decline",
                approval["id"].as_str().unwrap()
            ),
        ),
        &world.bob,
        json!({"reason":"Private decline reason"}),
        200,
    )
    .await;
    let task = create_task(world.public, &agent, "requests", "Versioned task").await;
    let task_path = format!("{base}/tasks/{}", task["task_id"].as_str().unwrap());
    json_call(
        world.public,
        ("PATCH", &task_path),
        &agent,
        json!({"result":{"next":"First result"}}),
        200,
    )
    .await;
    json_call(
        world.public,
        ("POST", &format!("{base}/requests/ask")),
        &agent,
        json!({"to":world.bob_id,"question":"Private stale question", "task_id":task["task_id"]}),
        201,
    )
    .await;
    json_call(
        world.public,
        ("PATCH", &task_path),
        &agent,
        json!({"result":{"next":"Newer result"}}),
        200,
    )
    .await;
    json_call(
        world.public,
        ("POST", &format!("{task_path}/finish")),
        &agent,
        json!({"state":"failed","reason":"Private failure reason","tried":"Private tried words"}),
        200,
    )
    .await;
    let page = timeout(Duration::from_secs(10), async {
        loop {
            let page = json_get(world.internal, "/v1/namespaces/team/audit-events?kind=request.created&kind=request.resolved&kind=request.stale&kind=task.finished&limit=100", &world.alice).await;
            if page["items"].as_array().unwrap().len() == 7 { break page; }
            sleep(Duration::from_millis(20)).await;
        }
    }).await.unwrap();
    let text = page.to_string();
    for private in [
        "Private question words",
        "Private option label",
        "Private written answer",
        "Private approval action",
        "Private approval value",
        "Private value name",
        "Private decline reason",
        "Private stale question",
        "Private tried words",
        "request.held",
        "request.hold_taken_back",
    ] {
        assert!(!text.contains(private), "{private}: {text}");
    }
    world.shutdown().await;
}
