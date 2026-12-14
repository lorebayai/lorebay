mod export;
mod list;
mod support;

use std::sync::atomic::Ordering;
use std::time::Duration;

use tokio::time::sleep;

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
    AuditedWorld, ExpectedEvents, HostSetupIds, WEB_BASE, browser_session, connect_agent,
    create_knowledge, create_request, create_space, create_task, delete_knowledge, json_get,
    personal_namespace_slug, raw_get, seed_host_records, start_audited_server, stop_server,
    upload_task_file, wait_for_events, wait_for_hidden_events, wait_for_items,
};
use crate::helpers::users_file_builder;

#[tokio::test]
async fn list_audit_events_returns_filtered_pages_for_admin() {
    let world = start_audited_server().await;
    let expected = seed_filtered_world(&world).await;

    wait_for_events(world.internal, &world.alice, &expected).await;
    let first_page = wait_for_hidden_events(world.internal, &world.alice, 2).await;
    assert_actor_variants_and_nulls(&first_page, &expected);
    assert_targets_and_links(&first_page, &expected, WEB_BASE);
    assert_filters_and_bounds(&world, &expected, &first_page).await;
    assert_pagination_and_binding(&world, &first_page).await;
    assert_deleted_task_and_file_names(&world, &expected).await;
    assert_removed_person_history(&world, &expected).await;
    assert_paused_read_and_hidden_move(&world, &expected).await;
    assert_host_named_reader(world.internal, &world.bob, &world.policy).await;

    world.shutdown().await;
}

async fn seed_filtered_world(world: &AuditedWorld) -> ExpectedEvents {
    let (alice, bob, carol) = (&world.alice, &world.bob, &world.carol);
    let (public, internal) = (world.public, world.internal);
    let visible = create_space(public, alice, "Visible Space").await;
    let visible_slug = visible["slug"].as_str().unwrap();
    let bob_shared = create_space(public, bob, "Shared Policy Space").await;
    let shared_slug = bob_shared["slug"].as_str().unwrap();
    let hidden = create_space(public, bob, "Hidden Space").await;
    let hidden_slug = hidden["slug"].as_str().unwrap();

    support::add_space_member(public, bob, shared_slug, "alice", "contributor").await;
    let shared_knowledge = create_knowledge(public, bob, shared_slug, "Before Removal Name").await;
    create_knowledge(public, alice, visible_slug, "Alice Guide").await;
    create_knowledge(public, bob, hidden_slug, "Secret Guide").await;
    let deleted = create_knowledge(public, alice, visible_slug, "Deleted Guide").await;
    delete_knowledge(
        public,
        alice,
        visible_slug,
        deleted["key"].as_str().unwrap(),
    )
    .await;
    support::add_space_member(public, alice, visible_slug, "carol", "admin").await;
    create_knowledge(public, carol, visible_slug, "Carol Note").await;

    let alice_agent = connect_agent((public, internal), "alice", visible_slug, "Scout").await;
    let carol_agent = connect_agent((public, internal), "carol", visible_slug, "CarolBot").await;
    let alice_task = create_task(public, &alice_agent, visible_slug, "Agent task").await;
    let task_id = alice_task["task_id"].as_str().unwrap();
    let uploaded_file = upload_task_file(
        public,
        &alice_agent,
        (visible_slug, task_id),
        ("task-note.txt", "Task file content"),
    )
    .await;
    create_task(public, &carol_agent, visible_slug, "Carol task").await;
    let created_request = create_request(public, &alice_agent, task_id).await;
    let setup = HostSetupIds {
        space_slug: visible_slug.to_owned(),
        carol_id: world.carol_id.clone(),
    };
    let host_ids = seed_host_records(world, setup).await;
    ExpectedEvents {
        alice_id: world.alice_id.clone(),
        bob_id: world.bob_id.clone(),
        carol_id: world.carol_id.clone(),
        carol_token: carol.clone(),
        visible_slug: visible_slug.to_owned(),
        shared_slug: shared_slug.to_owned(),
        shared_knowledge_key: shared_knowledge["key"].as_str().unwrap().to_owned(),
        alice_task,
        uploaded_file,
        created_request,
        host_ids,
    }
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
async fn export_audit_events_csv_streams_filtered_view_and_records_export() {
    let world = start_audited_server().await;
    let alice = &world.alice.clone();
    let bob = &world.bob.clone();
    let visible = create_space(world.public, alice, "Quoted, \"Space\"\nName").await;
    let visible_slug = visible["slug"].as_str().unwrap();
    create_knowledge(world.public, alice, visible_slug, "CSV Entry 1").await;
    create_knowledge(world.public, alice, visible_slug, "CSV Entry 2").await;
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

    let _ = support::seed_csv_batch_events(&world, visible_slug, 102).await;
    wait_for_items(
        world.internal,
        alice,
        "/v1/namespaces/team/audit-events?kind=task.checkpoint_added&limit=100",
        100,
    )
    .await;
    wait_for_items(
        world.internal,
        alice,
        "/v1/namespaces/team/audit-events?kind=task.started",
        1,
    )
    .await;
    wait_for_hidden_events(world.internal, alice, 2).await;

    assert_csv_negotiation_and_guards(&world).await;
    assert_csv_stream_and_cells(&world, &live_task, visible_slug).await;
    assert_interrupted_export_records(&world).await;
    assert_demoted_export_refused(&world).await;

    world.shutdown().await;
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

    world.policy.refuse_reads.store(true, Ordering::SeqCst);
    let refused = support::problem_get(
        world.internal,
        "/v1/namespaces/team/audit-events",
        &world.alice,
        403,
    )
    .await;
    assert_eq!(refused["code"], "test.audit_refused");
    assert_eq!(refused["exit_code"], 1);
    assert_eq!(refused["detail"], "This audit log read is refused.");

    for foreign_slug in ["unknown", "bob"] {
        let foreign = support::problem_get(
            world.internal,
            &format!("/v1/namespaces/{foreign_slug}/audit-events"),
            &world.alice,
            404,
        )
        .await;
        assert_eq!(foreign["code"], "not_found.generic", "{foreign}");
        assert_eq!(foreign["exit_code"], 4, "{foreign}");
    }
    world.policy.refuse_reads.store(false, Ordering::SeqCst);

    let ignored = json_get(
        world.internal,
        "/v1/namespaces/team/audit-events?ignored_param=1",
        &world.alice,
    )
    .await;
    assert!(ignored["items"].is_array());
}
