mod export;
mod list;
pub(super) mod support;

use axum::Extension;
use lorebay_core::{NewTenant, TenantDetails, TenantKind};
use lorebay_http::ListenerKind;
use tokio::net::TcpListener;
use tokio::time::Instant;
use uuid::Uuid;

use crate::auth_boundary::mounted_body;
use crate::helpers::{Commit, Records, observed_library};

use self::list::{
    assert_actor_variants_and_nulls, assert_deleted_task_and_file_names,
    assert_filtered_space_pages, assert_filters_and_bounds, assert_host_named_reader,
    assert_kind_filters, assert_pagination_and_binding, assert_paused_read_and_hidden_move,
    assert_removed_person_history, assert_targets_and_links, page_target_ids,
};
use self::support::{
    AuditedWorld, ExpectedEvents, HostSetupIds, WEB_BASE, connect_agent, create_knowledge,
    create_space, create_task, delete_knowledge, json_get, propose_knowledge, raw_get,
    seed_host_records, start_audited_server, start_audited_server_with_tenants, stop_server,
    upload_task_file, wait_for_audit_page, wait_for_events, wait_for_hidden_events, wait_for_items,
};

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

#[tokio::test]
async fn list_audit_events_preserves_visible_history() {
    let mut world = start_audited_server().await;
    let expected = seed_filtered_world(&world).await;
    wait_for_events(world.internal, &world.alice, &expected).await;
    let page = wait_for_hidden_events(world.internal, &world.alice, 2).await;

    assert_actor_variants_and_nulls(&page, &expected);
    assert_targets_and_links(&page, &expected, WEB_BASE);
    assert_kind_filters(&world).await;
    assert_deleted_task_and_file_names(&world, &expected).await;
    assert_removed_person_history(&mut world, &expected).await;
    assert_paused_read_and_hidden_move(&world, &expected).await;
    assert_host_named_reader(world.internal, &world.bob, &world.policy).await;
    world.shutdown().await;
}

#[tokio::test]
async fn list_audit_events_pages_filtered_space_creations() {
    let world = start_audited_server().await;
    let older = create_space(world.public, &world.alice, "Earlier Space").await;
    let newer = create_space(world.public, &world.alice, "Later Space").await;
    let other = create_space(world.public, &world.bob, "Other Author's Space").await;
    support::add_space_member(
        world.public,
        &world.bob,
        other["slug"].as_str().unwrap(),
        "alice",
        "viewer",
    )
    .await;
    wait_for_audit_page(
        world.internal,
        &world.alice,
        "/v1/namespaces/team/audit-events?kind=space.created",
        |page| {
            let ids = page_target_ids(page);
            [&older, &newer, &other]
                .iter()
                .all(|space| ids.contains(&&space["id"]))
        },
    )
    .await;
    assert_filtered_space_pages(&world, &newer, &older).await;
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

    let visible_slug = create_space(world.public, &world.alice, "Agent Audit Space").await["slug"]
        .as_str()
        .unwrap()
        .to_owned();
    let alice_agent = connect_agent(
        (world.public, world.internal),
        "alice",
        &visible_slug,
        "Scout",
    )
    .await;
    let raw = raw_get(
        world.internal,
        "/v1/namespaces/team/audit-events",
        &alice_agent,
        "",
    )
    .await;
    let refusal = mounted_body(&raw, 403);
    assert_eq!(refusal["code"], "caller.person_only", "{refusal}");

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
                lorebay_audit::routes(Default::default())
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
