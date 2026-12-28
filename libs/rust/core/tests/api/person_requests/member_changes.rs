use std::io::{Cursor, Read};
use std::sync::Arc;

use anyhow::Context as _;
use lorebay_core::{
    AllowAll, ApproveRequestOutcome, AskQuestion, Caller, Event, ExportScope, FeedFilters,
    FeedPosition, InboxPlace, InboxRequestFilters, LibraryState, NewSpace, PageOptions,
    PersonDetails, PersonRequestError, PersonRequestFilters, PersonRequestListItem,
    PersonRequestStatus, PersonRequestTarget, RemovalConfirmation, RequestDecline, SpaceChanges,
    SpaceHoldScope, SpaceMemberError, SpaceMemberFilters, SpaceRole, WaitingRequestFilters,
    WriteOperation, add_space_member, ask_question, change_agent_member_role, change_person,
    change_space, create_space_as_owner, decide_agent_join, decline_request, get_goal,
    list_arrivals, list_feed, list_inbox_requests, list_person_requests, list_space_members,
    list_waiting_requests, read_agent_admissions, read_export_content, read_person_request,
    read_person_request_by_id, read_space, read_space_agent_member, read_space_member,
    remove_agent, remove_space_member, resolve_tenant_person_id, set_goal, withdraw_person_request,
};
use lorebay_http::PageSizes;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use uuid::Uuid;
use zip::ZipArchive;

use super::super::agent_file_stores::support::{StoreFixture, bytes};
use super::super::catch_up::index_feed;
use super::super::exports::{build_export, fresh_state};
use super::super::goals;
use super::super::helpers::{
    Fixture, Gates, Pause, SPACE, TENANT_ID, browser, change_space_member_role, new_task, next_pid,
    notification_reads, rm_person, wait_for_events, with_local_blob_stores, with_postgres,
    with_sqlite,
};
use super::super::pins::RefuseWrite;
use super::super::space_hold::hold_for_review;
use super::control_changes::{OneMore, approve, ask_on, assert_resolved, lead_with_agent, request};
use super::writes::{member, person};

#[tokio::test]
async fn read_request_names_member_to_parties_of_open_request_alone() {
    with_postgres(async |fixture| shows_member_details(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shows_member_details(fixture).await.unwrap()).await;
}

async fn shows_member_details(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    person(fixture, "lee").await?;
    let (bob, _) = lead_with_agent(fixture, "bob").await?;
    let other = fixture.agent_named(&fixture.person, "Other").await;
    let id = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    for reader in [&bob, &other] {
        assert_private_read(fixture, reader, &id).await?;
    }
    for reader in [&fixture.person, &fixture.agent] {
        let (read, _) = read_person_request_by_id(&fixture.state, reader, &id).await?;
        let words = serde_json::to_value(read.details.words)?;
        assert_eq!(
            words["action"],
            "A change only the people it concerns can see"
        );
        assert_eq!(
            words["values"],
            json!([
                {"name": "Change", "value": "Add lee to Team as a Contributor"},
                {"name": "Person", "value": "lee (@lee)"},
                {"name": "Role", "value": "Contributor"}
            ])
        );
        assert_eq!(read.details.target.unwrap().title, "lee");
    }
    let listed = list_person_requests(
        &fixture.state,
        &bob,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(None, None)?,
    )
    .await?;
    let waiting = list_waiting_requests(
        &fixture.state,
        &fixture.person,
        PageOptions::new(None, None, PageSizes::default())?,
        WaitingRequestFilters::default(),
        None,
    )
    .await?;
    for item in listed.items.iter().chain(&waiting.items) {
        assert_private(item)?;
    }
    let notifications = notification_reads(
        fixture,
        (&AllowAll, &fixture.person),
        &[Uuid::parse_str(&id)?],
    )
    .await?;
    assert!(!format!("{notifications:?}").contains("lee"));
    let created = events(fixture, "request.created", 1).await?;
    assert!(!serde_json::to_string(&created)?.contains("lee"));
    Ok(())
}

#[tokio::test]
async fn read_request_hides_member_details_after_approval_or_withdrawal() {
    with_postgres(async |fixture| hides_closed_details(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| hides_closed_details(fixture).await.unwrap()).await;
}

async fn hides_closed_details(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    person(fixture, "lee").await?;
    let id = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    approve(&fixture.state, &browser(&fixture.person), &id).await?;
    assert_private_read(fixture, &fixture.person, &id).await?;
    let id = ask(fixture, "remove_member", json!({"member": "lee"})).await?;
    fixture
        .state
        .run_write(async |w| {
            withdraw_person_request(w, &fixture.agent, PersonRequestTarget::Id(&id), None).await
        })
        .await?;
    assert_private_read(fixture, &fixture.person, &id).await?;
    let resolved = events(fixture, "request.resolved", 1).await?;
    assert!(!serde_json::to_string(&resolved)?.contains("lee"));
    Ok(())
}

async fn assert_private_read(fixture: &Fixture, reader: &Caller, id: &str) -> anyhow::Result<()> {
    let (read, _) = read_person_request_by_id(&fixture.state, reader, id).await?;
    assert_private(&read.details)
}

fn assert_private(item: &PersonRequestListItem) -> anyhow::Result<()> {
    let words = serde_json::to_value(&item.words)?;
    assert_eq!(
        words["action"],
        "A change only the people it concerns can see"
    );
    assert_eq!(words["values"], json!([]));
    assert!(item.target.is_none(), "{:?}", item.target);
    Ok(())
}

const DECLINE_REASON: &str = "Lee hands the work over first.";

#[tokio::test]
async fn decline_reason_of_member_change_reaches_its_parties_alone() {
    with_local_blob_stores(async |store| reads_reason(store).await.unwrap()).await;
}

async fn reads_reason(store: &StoreFixture) -> anyhow::Result<()> {
    let fixture = &store.fixture;
    fixture.space().await;
    person(fixture, "lee").await?;
    let viewer = person(fixture, "vic").await?;
    member(fixture, "vic", SpaceRole::Viewer).await?;
    let owner = person(fixture, "olive").await?;
    member(fixture, "olive", SpaceRole::Owner).await?;
    let id = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    decline(fixture, &fixture.person, &id, Some(DECLINE_REASON)).await?;
    index_feed(fixture, 2, |record| record.kind == "request").await;
    let state = fresh_state(store, Gates::default());

    for party in [&fixture.person, &fixture.agent] {
        assert!(
            read_texts(fixture, party, &id)
                .await?
                .iter()
                .all(|read| read.contains(DECLINE_REASON))
        );
    }
    let export = export_text(store, &state, &fixture.person, &id).await?;
    assert!(export.iter().all(|file| file.contains(DECLINE_REASON)));

    for other in [&viewer, &owner] {
        for read in read_texts(fixture, other, &id).await? {
            assert!(!read.contains(DECLINE_REASON), "{read}");
        }
    }
    let repeated = decline(fixture, &owner, &id, None).await.unwrap_err();
    assert_eq!(repeated.code(), "request.already_decided");
    assert!(
        !format!("{repeated:?}").contains(DECLINE_REASON),
        "{repeated:?}"
    );
    for file in export_text(store, &state, &owner, &id).await? {
        assert!(!file.contains(DECLINE_REASON), "{file}");
    }
    Ok(())
}

async fn decline(
    fixture: &Fixture,
    person: &Caller,
    id: &str,
    reason: Option<&str>,
) -> Result<(), PersonRequestError> {
    let person = browser(person);
    let declined = RequestDecline::builder()
        .reason(reason.map(String::from))
        .build();
    fixture
        .state
        .run_write(async |w| decline_request(w, &person, SPACE, id, declined).await)
        .await?;
    Ok(())
}

/// The request alone, the space's requests and its Feed, as the reader gets them.
async fn read_texts(fixture: &Fixture, reader: &Caller, id: &str) -> anyhow::Result<[String; 3]> {
    let (read, _) = read_person_request_by_id(&fixture.state, reader, id).await?;
    let page = PageOptions::new(None, None, PageSizes::default())?;
    let filters = PersonRequestFilters::new(None, None)?;
    let listed = list_person_requests(&fixture.state, reader, SPACE, page, filters).await?;
    let (filters, position) = (FeedFilters::default(), FeedPosition::default());
    let feed = list_feed(&fixture.state, reader, "team", filters, position).await?;
    Ok([
        serde_json::to_string(&read)?,
        serde_json::to_string(&listed.items)?,
        serde_json::to_string(&feed)?,
    ])
}

/// The request's two files in a space export the reader starts and downloads.
async fn export_text(
    store: &StoreFixture,
    state: &LibraryState,
    reader: &Caller,
    id: &str,
) -> anyhow::Result<[String; 2]> {
    let export = build_export(store, state, reader, ExportScope::Space(SPACE)).await;
    let export = export.id.to_string();
    let content = read_export_content(state, &store.streams, reader, &export, None).await?;
    let mut zip = ZipArchive::new(Cursor::new(bytes(content).await))?;
    let mut files = [String::new(), String::new()];
    for (file, extension) in files.iter_mut().zip(["json", "md"]) {
        zip.by_name(&format!("requests/{id}.{extension}"))?
            .read_to_string(file)?;
    }
    Ok(files)
}

#[tokio::test]
async fn withdrawal_reason_of_member_change_reaches_its_parties_alone() {
    with_local_blob_stores(async |store| reads_withdrawal(store).await.unwrap()).await;
}

async fn reads_withdrawal(store: &StoreFixture) -> anyhow::Result<()> {
    const GONE: &str = "The member is no longer in this space.";
    let fixture = &store.fixture;
    fixture.space().await;
    contributors(fixture, &["lee"]).await?;
    let owner = person(fixture, "olive").await?;
    member(fixture, "olive", SpaceRole::Owner).await?;
    let wanted = json!({"member": "lee", "role": "admin"});
    let id = ask(fixture, "change_member", wanted).await?;
    let confirmed = RemovalConfirmation::Confirmed;
    remove_space_member(&fixture.state, &fixture.person, SPACE, "lee", confirmed).await?;
    approve(&fixture.state, &browser(&fixture.person), &id).await?;

    for party in [&fixture.person, &fixture.agent] {
        let (read, _) = read_person_request_by_id(&fixture.state, party, &id).await?;
        assert_eq!(read.details.reason.as_deref(), Some(GONE));
    }
    let (read, _) = read_person_request_by_id(&fixture.state, &owner, &id).await?;
    let details = &read.details;
    assert_eq!((&details.reason, &details.reason_code), (&None, &None));
    assert_eq!((&details.cause, &read.decided_by), (&None, &None));
    let refused = decline(fixture, &owner, &id, None).await.unwrap_err();
    let PersonRequestError::Withdrawn(detail) = refused else {
        panic!("{refused:?}");
    };
    let detail = detail.english();
    assert!(!detail.contains(GONE), "{detail}");
    let state = fresh_state(store, Gates::default());
    for file in export_text(store, &state, &owner, &id).await? {
        assert!(!file.contains(GONE), "{file}");
    }
    Ok(())
}

#[tokio::test]
async fn approve_request_adds_member_when_agent_asked() {
    with_postgres(async |fixture| adds(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| adds(fixture).await.unwrap()).await;
}

async fn adds(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    person(fixture, "lee").await?;
    person(fixture, "sam").await?;
    let id = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    assert_target(fixture, &id, ("person", "lee")).await?;
    let joining = (None, Some(SpaceRole::Viewer), None);
    let changes = SpaceChanges::with_access(None, None, None, (None, None), joining)?;
    let owner = browser(&fixture.person);
    fixture
        .state
        .run_write(async |w| change_space(w, &owner, SPACE, changes).await)
        .await?;
    assert!(role_of(fixture, "lee").await?.is_none());

    approve(&fixture.state, &owner, &id).await?;
    let joined = role_of(fixture, "lee").await?;
    assert_eq!(joined, Some(SpaceRole::Contributor));
    let approved = approval_event(fixture, "member.added", &id).await?;
    add_space_member(&fixture.state, &owner, SPACE, "sam", SpaceRole::Contributor).await?;
    assert_like_own(fixture, approved, "sam").await?;

    let again = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    let held = request(fixture, &again).await?.details.already_holds;
    assert_eq!(held.as_deref(), Some("lee is already a member of Team."));
    Ok(())
}

#[tokio::test]
async fn approve_request_refuses_add_when_person_left_organization() {
    with_postgres(async |fixture| refuses_left(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_left(fixture).await.unwrap()).await;
}

async fn refuses_left(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let lee = person(fixture, "lee").await?;
    let id = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    rm_person(&fixture.state, TENANT_ID, &lee.person_id).await?;

    let refused = approve(&fixture.state, &browser(&fixture.person), &id).await;
    assert_eq!(refused.unwrap_err().code(), "member.not_in_tenant");
    let status = request(fixture, &id).await?.details.status;
    assert_eq!(status, PersonRequestStatus::Pending);
    Ok(())
}

#[tokio::test]
async fn approve_request_changes_member_role_when_agent_asked() {
    with_postgres(async |fixture| changes(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| changes(fixture).await.unwrap()).await;
}

async fn changes(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    contributors(fixture, &["lee", "sam"]).await?;
    let wanted = json!({"member": "lee", "role": "admin"});
    let id = ask(fixture, "change_member", wanted).await?;
    assert_target(fixture, &id, ("person", "lee")).await?;

    let owner = browser(&fixture.person);
    approve(&fixture.state, &owner, &id).await?;
    assert_eq!(role_of(fixture, "lee").await?, Some(SpaceRole::Admin));
    let approved = approval_event(fixture, "member.changed", &id).await?;
    change_space_member_role(&fixture.state, &owner, SPACE, "sam", SpaceRole::Admin).await?;
    assert_like_own(fixture, approved, "sam").await
}

#[tokio::test]
async fn approve_request_changes_agent_role_when_agent_asked() {
    with_postgres(async |fixture| changes_agent(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| changes_agent(fixture).await.unwrap()).await;
}

async fn changes_agent(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (bob, agent) = lead_with_agent(fixture, "bob").await?;
    let other = fixture.agent_named(&bob, "Other agent").await;
    let wanted = json!({"member": "bob agent", "sponsor": "bob", "role": "viewer"});
    let id = ask(fixture, "change_member", wanted).await?;
    assert_target(fixture, &id, ("agent", "bob agent")).await?;
    assert_private_read(fixture, &bob, &id).await?;

    let owner = browser(&fixture.person);
    approve(&fixture.state, &owner, &id).await?;
    let changed = read_space_agent_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        &bob.person_id,
        agent.agent()?,
    )
    .await?;
    assert_eq!(changed.role, SpaceRole::Viewer);
    let approved = approval_event(fixture, "member.changed", &id).await?;
    change_agent_member_role(
        &fixture.state,
        &owner,
        SPACE,
        other.agent()?,
        "bob",
        SpaceRole::Viewer,
    )
    .await?;
    assert_like_own(fixture, approved, other.agent()?).await?;

    let wanted = json!({"member": "bob agent", "sponsor": "bob", "role": "viewer"});
    let again = ask(fixture, "change_member", wanted).await?;
    let held = request(fixture, &again).await?.details.already_holds;
    let holds = "bob's bob agent is already a Viewer of Team.";
    assert_eq!(held.as_deref(), Some(holds));
    remove_agent(&fixture.state, &bob, SPACE, agent.agent()?, true).await?;
    let outcome = approve(&fixture.state, &owner, &again).await?;
    let ApproveRequestOutcome::Withdrawn(decided) = outcome else {
        panic!("{outcome:?}");
    };
    let reason = decided.request.details.reason.as_deref();
    assert_eq!(reason, Some("The member is no longer in this space."));
    Ok(())
}

#[tokio::test]
async fn return_request_says_who_removed_agent_and_its_role() {
    with_postgres(async |fixture| shows_removal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shows_removal(fixture).await.unwrap()).await;
}

async fn shows_removal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (bob, bob_agent) = lead_with_agent(fixture, "bob").await?;
    let (state, agent) = (&fixture.state, bob_agent.agent()?);
    let owner = browser(&fixture.person);
    let pending = async || anyhow::Ok(read_agent_admissions(state, &bob, agent).await?);
    remove_agent(state, &fixture.person, SPACE, agent, true).await?;
    fixture.join_agent(&bob_agent, SPACE).await;
    let asked = pending().await?.remove(0).request.context("first ask")?;
    decide_agent_join(state, &owner, &asked, false).await?;
    fixture.join_agent(&bob_agent, SPACE).await;
    let viewer = SpaceRole::Viewer;
    change_space_member_role(state, &owner, SPACE, "bob", viewer).await?;

    let id = pending().await?.remove(0).request.context("second ask")?;
    let value = async |name: &str| {
        let (read, _) = read_person_request_by_id(state, &fixture.person, &id).await?;
        let words = serde_json::to_value(read.details.words)?;
        let rows = words["values"].as_array().context("values")?;
        let row = rows.iter().find(|row| row["name"] == name).context("row")?;
        anyhow::Ok(row["value"].clone())
    };
    assert_ne!(value("Removed by").await?, value("Sponsor").await?);
    assert!(value("Removed on").await?.is_string());
    assert_eq!(value("Role").await?, "Viewer");
    approve(state, &owner, &id).await?;
    change_space_member_role(state, &owner, SPACE, "bob", SpaceRole::Contributor).await?;
    assert_eq!(value("Role").await?, "Viewer");

    // A join removed while it still waits is dated too.
    let changes = SpaceChanges::new(None, None, None, Some(true), None)?;
    state
        .run_write(async |write| change_space(write, &fixture.person, SPACE, changes).await)
        .await?;
    let other = fixture.agent_named(&bob, "Waiting agent").await;
    remove_agent(state, &fixture.person, SPACE, other.agent()?, true).await?;
    fixture.join_agent(&other, SPACE).await;
    let asks = read_agent_admissions(state, &bob, other.agent()?).await?;
    let again = asks[0].request.as_ref().context("return")?;
    let (read, _) = read_person_request_by_id(state, &fixture.person, again).await?;
    let words = serde_json::to_value(read.details.words)?;
    let rows = words["values"].as_array().context("values")?;
    assert!(
        rows.iter().any(|row| row["name"] == "Removed on"),
        "{words}"
    );
    Ok(())
}

#[tokio::test]
async fn approve_request_removes_member_when_agent_asked() {
    with_postgres(async |fixture| removes(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| removes(fixture).await.unwrap()).await;
}

async fn removes(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    lead_with_agent(fixture, "lee").await?;
    let (sam, _) = lead_with_agent(fixture, "sam").await?;
    let id = ask(fixture, "remove_member", json!({"member": "lee"})).await?;
    assert_target(fixture, &id, ("person", "lee")).await?;
    assert_shows_preview(fixture, &id, "lee").await?;
    assert_private_read(fixture, &sam, &id).await?;

    let owner = browser(&fixture.person);
    approve(&fixture.state, &owner, &id).await?;
    assert!(role_of(fixture, "lee").await?.is_none());
    let approved = approval_event(fixture, "member.removed", &id).await?;
    let confirmed = RemovalConfirmation::Confirmed;
    remove_space_member(&fixture.state, &owner, SPACE, "sam", confirmed).await?;
    assert_like_own(fixture, approved, "sam").await
}

#[tokio::test]
async fn approve_request_withdraws_when_member_is_gone() {
    with_postgres(async |fixture| withdraws_gone(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdraws_gone(fixture).await.unwrap()).await;
}

async fn withdraws_gone(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    contributors(fixture, &["lee"]).await?;
    let wanted = json!({"member": "lee", "role": "admin"});
    let id = ask(fixture, "change_member", wanted).await?;
    let confirmed = RemovalConfirmation::Confirmed;
    remove_space_member(&fixture.state, &fixture.person, SPACE, "lee", confirmed).await?;
    // A session hears what arrives after its first read.
    list_arrivals(&fixture.state, &fixture.agent, None).await?;

    let outcome = approve(&fixture.state, &browser(&fixture.person), &id).await?;
    let ApproveRequestOutcome::Withdrawn(decided) = outcome else {
        panic!("{outcome:?}");
    };
    let request = decided.request;
    assert_eq!(request.details.status, PersonRequestStatus::Withdrawn);
    let reason = request.details.reason.as_deref();
    assert_eq!(reason, Some("The member is no longer in this space."));
    assert_eq!(request.decided_by.as_deref(), Some("alice"));
    let named = |event: &Event| event.metadata.get("request") == Some(&json!(id));
    assert!(
        events(fixture, "member.changed", 0)
            .await?
            .iter()
            .all(|e| !named(e))
    );
    let withdrawn = events(fixture, "request.withdrawn", 1).await?;
    assert_eq!(withdrawn.len(), 1);
    assert!(!serde_json::to_string(&withdrawn)?.contains("lee"));
    let arrivals = list_arrivals(&fixture.state, &fixture.agent, None).await?;
    assert!(!serde_json::to_string(&arrivals.items)?.contains("lee"));
    let told = arrivals.items.iter();
    assert!(
        told.map(|item| &item.request_id)
            .any(|told| told.as_ref() == Some(&id)),
        "{arrivals:?}"
    );
    Ok(())
}

#[tokio::test]
async fn approve_request_stays_approved_when_it_makes_approver_viewer() {
    with_postgres(async |fixture| demotes_approver(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| demotes_approver(fixture).await.unwrap()).await;
}

async fn demotes_approver(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Owner).await?;
    let myself = json!({"member": fixture.person.person_id, "role": "viewer"});
    let id = ask(fixture, "change_member", myself).await?;

    let owner = browser(&fixture.person);
    assert_resolved(&approve(&fixture.state, &owner, &id).await?);
    // The list caps an agent's role at its person's.
    let page = PageOptions::new(None, None, PageSizes::default())?;
    let filters = SpaceMemberFilters::default();
    let listed = list_space_members(&fixture.state, &bob, SPACE, page, filters).await?;
    let demoted = listed
        .items
        .iter()
        .find(|group| group.person.id == fixture.person.person_id)
        .expect("the approver's row");
    assert_eq!(demoted.role, SpaceRole::Viewer);
    assert_eq!(demoted.agents[0].role, SpaceRole::Viewer);
    let status = request(fixture, &id).await?.details.status;
    assert_eq!(status, PersonRequestStatus::Resolved);
    assert_resolved(&approve(&fixture.state, &owner, &id).await?);
    assert_eq!(events(fixture, "request.resolved", 1).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn approve_request_answers_approver_who_removed_themselves() {
    with_postgres(async |fixture| removes_approver(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| removes_approver(fixture).await.unwrap()).await;
}

async fn removes_approver(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Owner).await?;
    let myself = json!({"member": fixture.person.person_id});
    let id = ask(fixture, "remove_member", myself).await?;

    let outcome = approve(&fixture.state, &browser(&fixture.person), &id).await?;
    assert_resolved(&outcome);
    let (read, _) = read_person_request_by_id(&fixture.state, &bob, &id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Resolved);
    Ok(())
}

#[tokio::test]
async fn approve_request_resolves_when_member_already_left() {
    with_postgres(async |fixture| resolves_left(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| resolves_left(fixture).await.unwrap()).await;
}

async fn resolves_left(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    contributors(fixture, &["lee"]).await?;
    let id = ask(fixture, "remove_member", json!({"member": "lee"})).await?;
    let confirmed = RemovalConfirmation::Confirmed;
    remove_space_member(&fixture.state, &fixture.person, SPACE, "lee", confirmed).await?;

    let held = request(fixture, &id).await?.details.already_holds;
    assert_eq!(held.as_deref(), Some("lee is no longer a member of Team."));
    assert_resolved(&approve(&fixture.state, &browser(&fixture.person), &id).await?);
    assert_eq!(events(fixture, "member.removed", 1).await?.len(), 1);
    Ok(())
}

#[tokio::test]
async fn approve_request_refuses_second_add_past_limit() {
    with_postgres(async |fixture| adds_together(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| adds_in_turn(fixture).await.unwrap()).await;
}

async fn adds_together(fixture: &Fixture) -> anyhow::Result<()> {
    let [first, second] = two_additions(fixture).await?;
    let held = Pause::default();
    let limited = |gates: Gates| {
        fixture.state_with(Gates {
            entitlements: Some(Arc::new(OneMore::Person)),
            ..gates
        })
    };
    let paused = limited(Gates {
        before_commit: Some(held.gate()),
        ..Gates::default()
    });
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let watched = limited(Gates {
        report_pid: Some(report_pid),
        ..Gates::default()
    });
    let owner = browser(&fixture.person);
    let approval = tokio::spawn({
        let owner = owner.clone();
        async move { approve(&paused, &owner, &first).await }
    });
    held.reached().await;
    let refused = tokio::spawn(async move { approve(&watched, &owner, &second).await });
    fixture.wait_for_lock(next_pid(&mut pid).await).await;
    held.release();
    approval.await??;
    assert_eq!(refused.await?.unwrap_err().code(), "test.people");
    assert!(role_of(fixture, "sam").await?.is_none());
    Ok(())
}

async fn adds_in_turn(fixture: &Fixture) -> anyhow::Result<()> {
    let [first, second] = two_additions(fixture).await?;
    let limited = fixture.state_with(Gates {
        entitlements: Some(Arc::new(OneMore::Person)),
        ..Gates::default()
    });
    let owner = browser(&fixture.person);
    approve(&limited, &owner, &first).await?;
    let error = approve(&limited, &owner, &second).await.unwrap_err();
    assert_eq!(error.code(), "test.people");
    let status = request(fixture, &second).await?.details.status;
    assert_eq!(status, PersonRequestStatus::Pending);
    assert!(role_of(fixture, "sam").await?.is_none());
    Ok(())
}

async fn two_additions(fixture: &Fixture) -> anyhow::Result<[String; 2]> {
    fixture.space().await;
    person(fixture, "lee").await?;
    person(fixture, "sam").await?;
    let first = ask(fixture, "add_member", json!({"person": "lee"})).await?;
    let second = ask(fixture, "add_member", json!({"person": "sam"})).await?;
    Ok([first, second])
}

#[tokio::test]
async fn approve_request_changes_original_person_when_stranger_takes_username() {
    with_postgres(async |fixture| follows_person(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| follows_person(fixture).await.unwrap()).await;
}

async fn follows_person(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let lee = person(fixture, "lee").await?;
    member(fixture, "lee", SpaceRole::Contributor).await?;
    let wanted = json!({"member": "lee", "role": "admin"});
    let id = ask(fixture, "change_member", wanted).await?;
    let renamed = PersonDetails::new("old-lee".into(), "old-lee".into())?;
    fixture
        .state
        .run_write(async |w| change_person(w, TENANT_ID, &lee.person_id, renamed).await)
        .await?;
    contributors(fixture, &["lee"]).await?;

    approve(&fixture.state, &browser(&fixture.person), &id).await?;
    assert_eq!(role_of(fixture, "old-lee").await?, Some(SpaceRole::Admin));
    assert_eq!(role_of(fixture, "lee").await?, Some(SpaceRole::Contributor));
    Ok(())
}

#[tokio::test]
async fn ask_approval_says_who_may_change_member_when_person_may_not() {
    with_postgres(async |fixture| refuses_who(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_who(fixture).await.unwrap()).await;
}

async fn refuses_who(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Owner).await?;
    person(fixture, "lee").await?;
    let (state, owner) = (&fixture.state, &fixture.person);
    change_space_member_role(state, owner, SPACE, "alice", SpaceRole::Admin).await?;
    let owners = "Only Owners of Team can make this change.";
    let raise = json!({"member": "bob", "role": "admin"});
    for (operation, arguments) in [
        ("add_member", json!({"person": "lee", "role": "owner"})),
        ("change_member", raise.clone()),
        ("remove_member", json!({"member": "bob"})),
    ] {
        assert_refused(fixture, (operation, arguments), owners).await;
    }
    change_space_member_role(state, owner, SPACE, "alice", SpaceRole::Contributor).await?;
    let leads = "Only Owners and Admins of Team can make this change.";
    // No one is looked up for a person who may not make the change.
    for asked in [
        ("change_member", raise),
        (
            "change_member",
            json!({"member": "nobody", "role": "admin"}),
        ),
        (
            "change_member",
            json!({"member": "bot", "sponsor": "nobody", "role": "viewer"}),
        ),
        ("remove_member", json!({"member": "nobody"})),
    ] {
        assert_refused(fixture, asked, leads).await;
    }
    Ok(())
}

#[tokio::test]
async fn ask_approval_answers_policy_refusal_when_person_to_add_is_unknown() {
    with_postgres(async |fixture| refuses_policy(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_policy(fixture).await.unwrap()).await;
}

async fn refuses_policy(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let frozen = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseWrite(WriteOperation::AddMember))),
        ..Gates::default()
    });
    let asked = ("add_member", json!({"person": "nobody"}));
    let refused = ask_on(&frozen, &fixture.agent, SPACE, asked).await;
    assert_eq!(refused.expect_err("a refused ask").code(), "test.frozen");
    Ok(())
}

async fn assert_refused(fixture: &Fixture, asked: (&str, Value), words: &str) {
    let refused = ask_on(&fixture.state, &fixture.agent, SPACE, asked).await;
    let error = refused.expect_err("a refused ask");
    assert_eq!(error.code(), "access.role_not_allowed");
    assert_eq!(error.to_string(), words);
}

#[tokio::test]
async fn approve_request_leaves_space_when_agent_asked() {
    with_postgres(async |fixture| leaves(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| leaves(fixture).await.unwrap()).await;
}

async fn leaves(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (bob, bob_agent) = lead_with_agent(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    member(fixture, "carol", SpaceRole::Contributor).await?;
    let state = &fixture.state;
    let goal = state
        .run_write(async |w| set_goal(w, &bob, SPACE, goals::input()).await)
        .await?;
    let asked_q = AskQuestion::builder()
        .to(bob.person_id())
        .question("Ship?")
        .build();
    let req_id = state
        .run_write(async |w| ask_question(w, &fixture.agent, SPACE, asked_q).await)
        .await?
        .request
        .details
        .id;
    let asked = ("leave_space", json!({"requests": "carol"}));
    let asked = ask_on(state, &bob_agent, SPACE, asked).await?;
    let id = asked.request.details.id;
    assert!(asked.say.unwrap_or_default().contains("leaving Team"));
    let handoffs = serde_json::to_value(&asked.request.details.words)?;
    assert_eq!(
        handoffs["leave_handoffs"]["requests"],
        json!(carol.person_id())
    );
    assert!(role_of(fixture, "bob").await?.is_some());
    assert!(read_space(state, &bob_agent, SPACE).await.is_ok());

    let refused = approve(state, &bob, &id).await.unwrap_err();
    assert_eq!(refused.code(), "caller.browser_only");
    assert!(role_of(fixture, "bob").await?.is_some());

    assert_renamed_recipient(fixture, (&carol, &bob, &bob_agent), &id).await?;
    let approved = approve(state, &browser(&bob), &id).await?;
    assert_resolved(&approved);
    let ApproveRequestOutcome::Done(decided) = approved else {
        panic!("{approved:?}");
    };
    let decided_words = serde_json::to_value(&decided.request.details.words)?;
    assert!(
        decided_words.to_string().contains("@old-carol"),
        "{decided_words}"
    );
    assert!(
        !decided_words.to_string().contains("(@carol)"),
        "{decided_words}"
    );
    assert_leave_effects(fixture, (&bob_agent, &carol), (&goal.key, &req_id, &id)).await
}

async fn assert_renamed_recipient(
    fixture: &Fixture,
    (carol, bob, bob_agent): (&Caller, &Caller, &Caller),
    id: &str,
) -> anyhow::Result<()> {
    let state = &fixture.state;
    // Rename carol and reuse the name so only the stored person ID gets the request and live label.
    let renamed = PersonDetails::new("old-carol".into(), "old-carol".into())?;
    state
        .run_write(async |w| change_person(w, TENANT_ID, &carol.person_id, renamed).await)
        .await?;
    contributors(fixture, &["carol"]).await?;
    let pending = read_person_request(state, bob, SPACE, id).await?;
    let filters = PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)?;
    let listed = list_person_requests(
        state,
        bob_agent,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        filters,
    )
    .await?;
    let listed_item = listed.items.iter().find(|item| item.id == id).unwrap();
    for words in [&pending.details.words, &listed_item.words] {
        let json = serde_json::to_value(words)?;
        assert!(json.to_string().contains("@old-carol"), "{json}");
        assert!(!json.to_string().contains("(@carol)"), "{json}");
    }
    Ok(())
}

async fn assert_leave_effects(
    fixture: &Fixture,
    (bob_agent, carol): (&Caller, &Caller),
    (goal_key, req_id, id): (&str, &str, &str),
) -> anyhow::Result<()> {
    let state = &fixture.state;
    assert!(role_of(fixture, "bob").await?.is_none());
    let agent_err = read_space(state, bob_agent, SPACE).await.unwrap_err();
    assert_eq!(agent_err.code(), "space.sponsor_removed");
    let moved_goal = get_goal(state, &fixture.person, SPACE, goal_key, None).await?;
    assert_eq!(
        moved_goal.goal.owner.id.to_string(),
        fixture.person.person_id()
    );
    let moved_req = read_person_request(state, &fixture.person, SPACE, req_id).await?;
    assert_eq!(
        moved_req.details.waits_on.map(|p| p.id.to_string()),
        Some(carol.person_id().to_owned())
    );
    let event = approval_event(fixture, "member.left", id).await?;
    assert_eq!(event.metadata["asked_by"], json!(bob_agent.agent()?));
    let found = list_person_requests(
        state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(
            Some(PersonRequestStatus::Resolved),
            Some("old-carol".into()),
        )?,
    )
    .await?;
    assert!(found.items.iter().any(|item| item.id == id), "{found:?}");
    let missed = list_person_requests(
        state,
        &fixture.person,
        SPACE,
        PageOptions::new(None, None, PageSizes::default())?,
        PersonRequestFilters::new(Some(PersonRequestStatus::Resolved), Some("@carol".into()))?,
    )
    .await?;
    assert!(missed.items.iter().all(|item| item.id != id), "{missed:?}");
    Ok(())
}

#[tokio::test]
async fn ask_leave_space_refuses_viewer_last_owner_and_held_space() {
    with_postgres(async |fixture| leave_refusals(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| leave_refusals(fixture).await.unwrap()).await;
}

async fn leave_refusals(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let last = ask_on(
        &fixture.state,
        &fixture.agent,
        SPACE,
        ("leave_space", json!({})),
    )
    .await;
    assert_eq!(last.unwrap_err().code(), "space.last_owner");
    assert!(role_of(fixture, "alice").await?.is_some());

    let viewer = person(fixture, "lee").await?;
    member(fixture, "lee", SpaceRole::Viewer).await?;
    let viewer_agent = fixture.agent_named(&viewer, "lee agent").await;
    let refused = ask_on(
        &fixture.state,
        &viewer_agent,
        SPACE,
        ("leave_space", json!({})),
    )
    .await;
    assert_eq!(refused.unwrap_err().code(), "access.role_not_allowed");
    assert!(role_of(fixture, "lee").await?.is_some());

    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    let scope = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    hold_for_review(&fixture.state, TENANT_ID, scope).await?;
    let held = ask_on(
        &fixture.state,
        &fixture.agent,
        SPACE,
        ("leave_space", json!({})),
    )
    .await;
    assert_eq!(held.unwrap_err().code(), "space.held");
    Ok(())
}

#[tokio::test]
async fn ask_approval_passes_hold_only_toward_lifting_it() {
    with_postgres(async |fixture| asks_held(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| asks_held(fixture).await.unwrap()).await;
}

async fn asks_held(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    contributors(fixture, &["lee"]).await?;
    let owner = browser(&fixture.person);
    hold_as_private(fixture).await?;

    for (operation, arguments, code) in [
        ("change_space", json!({"name": "Crew"}), "space.held"),
        ("remove_member", json!({"member": "alice"}), "space.held"),
        ("delete_space", json!({}), "caller.person_only"),
    ] {
        let asked = (operation, arguments);
        let refused = ask_on(&fixture.state, &fixture.agent, SPACE, asked).await;
        assert_eq!(refused.unwrap_err().code(), code, "{operation}");
    }
    for (operation, arguments) in [
        ("change_space", json!({"visibility": "open"})),
        ("remove_member", json!({"member": "lee"})),
        ("archive_space", json!({})),
    ] {
        let id = ask(fixture, operation, arguments).await?;
        let read = request(fixture, &id).await?.details;
        assert_eq!(read.held_space_detail, None, "{operation}");
        assert_eq!(read.decisions.len(), 2, "{operation}");
        assert_resolved(&approve(&fixture.state, &owner, &id).await?);
    }
    Ok(())
}

async fn hold_as_private(fixture: &Fixture) -> anyhow::Result<()> {
    let private = ask(fixture, "change_space", json!({"visibility": "private"})).await?;
    approve(&fixture.state, &browser(&fixture.person), &private).await?;
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    let scope = SpaceHoldScope::Space(Uuid::parse_str(&space.id)?);
    hold_for_review(&fixture.state, TENANT_ID, scope).await?;
    Ok(())
}

#[tokio::test]
async fn decline_request_is_refused_when_held_space_removal_is_own() {
    with_postgres(async |fixture| keeps_own_removal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| keeps_own_removal(fixture).await.unwrap()).await;
}

async fn keeps_own_removal(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    person(fixture, "eve").await?;
    member(fixture, "eve", SpaceRole::Owner).await?;
    let id = ask(fixture, "remove_member", json!({"member": "alice"})).await?;
    hold_as_private(fixture).await?;

    let read = request(fixture, &id).await?.details;
    assert!(read.held_space_detail.is_some());
    let owner = browser(&fixture.person);
    let declined = RequestDecline::default();
    let refused = fixture
        .state
        .run_write(async |w| decline_request(w, &owner, SPACE, &id, declined).await)
        .await;
    assert_eq!(refused.unwrap_err().code(), "space.held");
    Ok(())
}

#[tokio::test]
async fn approve_leave_refuses_changed_destination_and_id_collision() {
    with_postgres(async |fixture| leave_guards(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| leave_guards(fixture).await.unwrap()).await;
}

async fn leave_guards(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (bob, bob_agent) = lead_with_agent(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    member(fixture, "carol", SpaceRole::Contributor).await?;
    let _goal = fixture
        .state
        .run_write(async |w| set_goal(w, &bob, SPACE, goals::input()).await)
        .await?;
    let asked = ask_on(
        &fixture.state,
        &bob_agent,
        SPACE,
        ("leave_space", json!({"requests": "carol"})),
    )
    .await?;
    let id = asked.request.details.id;
    let words = serde_json::to_value(&asked.request.details.words)?;
    assert!(words.to_string().contains("Open requests"), "{words}");
    assert!(words.to_string().contains("@carol"), "{words}");

    // Another person takes Carol's UUID as their username while Carol becomes a Viewer.
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "carol",
        SpaceRole::Viewer,
    )
    .await?;
    let dave = person(fixture, "dave").await?;
    member(fixture, "dave", SpaceRole::Contributor).await?;
    let spoof = PersonDetails::new(carol.person_id().to_owned(), "Dave".into())?;
    fixture
        .state
        .run_write(async |w| change_person(w, TENANT_ID, &dave.person_id, spoof).await)
        .await?;
    let invalid = approve(&fixture.state, &browser(&bob), &id)
        .await
        .unwrap_err();
    assert_eq!(invalid.code(), "validation.failed");
    assert!(role_of(fixture, "bob").await?.is_some());

    // Changing the default Owner changes the goal's destination and requires a fresh ask.
    let goal_asked = ask_on(
        &fixture.state,
        &bob_agent,
        SPACE,
        ("leave_space", json!({})),
    )
    .await?;
    let goal_req = goal_asked.request.details.id;
    let eve = person(fixture, "eve").await?;
    member(fixture, "eve", SpaceRole::Owner).await?;
    change_space_member_role(&fixture.state, &eve, SPACE, "alice", SpaceRole::Contributor).await?;
    let changed = approve(&fixture.state, &browser(&bob), &goal_req)
        .await
        .unwrap_err();
    assert_eq!(changed.code(), "request.preview_changed");
    assert!(role_of(fixture, "bob").await?.is_some());
    assert_agent_task_changes_preview(fixture, (&bob, &bob_agent)).await
}

async fn assert_agent_task_changes_preview(
    fixture: &Fixture,
    (bob, bob_agent): (&Caller, &Caller),
) -> anyhow::Result<()> {
    // Starting new work on the agent changes its destructive effects and requires a fresh ask.
    let task_asked = ask_on(&fixture.state, bob_agent, SPACE, ("leave_space", json!({}))).await?;
    let task_req = task_asked.request.details.id;
    new_task(&fixture.state, bob_agent, "Working job").await;
    let task_changed = approve(&fixture.state, &browser(bob), &task_req)
        .await
        .unwrap_err();
    assert_eq!(task_changed.code(), "request.preview_changed");
    let preview = task_changed.problem().unwrap().preview.unwrap();
    let joined = format!("{preview:?}");
    assert!(
        joined.contains("bob agent") && joined.contains("1 tasks canceled"),
        "{joined}"
    );
    assert!(role_of(fixture, "bob").await?.is_some());
    Ok(())
}

#[tokio::test]
async fn ask_approval_names_agent_as_asking_agent_reads_it() {
    with_postgres(async |fixture| names_agents(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| names_agents(fixture).await.unwrap()).await;
}

/// The asking agent's own person goes unsaid; anyone else's agent carries theirs.
async fn names_agents(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    lead_with_agent(fixture, "bob").await?;
    fixture.agent_named(&fixture.person, "Other agent").await;
    for (member, sponsor, named) in [
        ("Other agent", "alice", "making Other agent a Viewer"),
        ("bob agent", "bob", "making bob's bob agent a Viewer"),
    ] {
        let wanted = json!({"member": member, "sponsor": sponsor, "role": "viewer"});
        let asked = ("change_member", wanted);
        let asked = ask_on(&fixture.state, &fixture.agent, SPACE, asked).await?;
        let say = asked.say.unwrap_or_default();
        assert!(say.contains(named), "{say}");
    }
    Ok(())
}

#[tokio::test]
async fn inbox_names_asking_agent_from_request_space() {
    with_postgres(async |f| assert_inbox_agent_space_name(f).await.unwrap()).await;
    with_sqlite(async |f, _| assert_inbox_agent_space_name(f).await.unwrap()).await;
}

async fn assert_inbox_agent_space_name(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let second = NewSpace::new("Second".to_owned(), Some("second".to_owned()))?;
    create_space_as_owner(&fixture.state, &fixture.person, second).await?;
    let alice = fixture.person.clone();
    let agent_one = fixture.agent_named(&alice, "SpaceOneName").await;
    let mut agent_two = agent_one.clone();
    agent_two.agent = agent_two.agent.map(|mut id| {
        id.name = "OldRemovedName".to_owned();
        id
    });
    fixture.join_agent(&agent_two, "second").await;
    let mut peer_in_two = fixture.agent_named(&alice, "PeerInTwo").await;
    peer_in_two.agent = peer_in_two.agent.map(|mut id| {
        id.name = "PeerInTwo".to_owned();
        id
    });
    fixture.join_agent(&peer_in_two, "second").await;
    let agent_id = agent_one.agent.as_ref().unwrap().id.clone();
    remove_agent(&fixture.state, &alice, "second", &agent_id, true).await?;
    let asked_one = ask_question_in(fixture, &agent_one, SPACE, &alice.person_id, "First?").await?;
    let asked_two =
        ask_question_in(fixture, &peer_in_two, "second", &alice.person_id, "Second?").await?;
    let inbox = list_inbox_requests(
        &fixture.state,
        &browser(&alice),
        PageOptions::new(None, None, PageSizes::default())?,
        InboxRequestFilters::default(),
        InboxPlace::default(),
    )
    .await?;
    let one = inbox
        .items
        .iter()
        .find(|item| item.request.id == asked_one)
        .expect("first space request in inbox");
    let two = inbox
        .items
        .iter()
        .find(|item| item.request.id == asked_two)
        .expect("second space request in inbox");
    assert_eq!(
        one.request.requester_agent_name.as_deref(),
        Some("SpaceOneName")
    );
    assert_eq!(
        two.request.requester_agent_name.as_deref(),
        Some("PeerInTwo")
    );
    Ok(())
}

async fn ask_question_in(
    fixture: &Fixture,
    agent: &Caller,
    space: &str,
    to: &str,
    question: &str,
) -> anyhow::Result<String> {
    let input = AskQuestion::builder()
        .to(to)
        .question(question.to_owned())
        .options(Vec::new())
        .build();
    let asked = fixture
        .state
        .run_write(async |w| ask_question(w, agent, space, input).await)
        .await?;
    Ok(asked.request.details.id)
}

async fn ask(fixture: &Fixture, operation: &str, arguments: Value) -> anyhow::Result<String> {
    let asked = (operation, arguments);
    let asked = ask_on(&fixture.state, &fixture.agent, SPACE, asked).await?;
    Ok(asked.request.details.id)
}

async fn contributors(fixture: &Fixture, names: &[&str]) -> anyhow::Result<()> {
    for name in names {
        person(fixture, name).await?;
        member(fixture, name, SpaceRole::Contributor).await?;
    }
    Ok(())
}

async fn role_of(fixture: &Fixture, name: &str) -> anyhow::Result<Option<SpaceRole>> {
    let id = resolve_tenant_person_id(&fixture.state, &fixture.person, name).await?;
    match read_space_member(&fixture.state, &fixture.person, SPACE, &id.to_string()).await {
        Ok(member) => Ok(Some(member.role)),
        Err(SpaceMemberError::NotFound) => Ok(None),
        Err(error) => Err(error.into()),
    }
}

async fn assert_target(
    fixture: &Fixture,
    id: &str,
    (kind, title): (&str, &str),
) -> anyhow::Result<()> {
    let target = request(fixture, id).await?.details.target;
    let target = target.expect("a member target");
    assert_eq!((target.kind.as_str(), target.title.as_str()), (kind, title));
    Ok(())
}

/// The values a removal's Approval shows say what its own preview says.
async fn assert_shows_preview(fixture: &Fixture, id: &str, name: &str) -> anyhow::Result<()> {
    let preview = RemovalConfirmation::Preview;
    let owner = browser(&fixture.person);
    let previewed = remove_space_member(&fixture.state, &owner, SPACE, name, preview).await;
    let Err(SpaceMemberError::ConfirmPreview(preview)) = previewed else {
        panic!("{previewed:?}");
    };
    let words = serde_json::to_value(request(fixture, id).await?.details.words)?;
    let shown: Vec<_> = words["values"]
        .as_array()
        .expect("the approval's values")
        .iter()
        .map(|value| (value["name"].clone(), value["value"].clone()))
        .collect();
    let [access, work] = preview.departure_lines();
    let agent = &preview.agents[0];
    assert_eq!(shown[2], (json!("Access"), json!(access.english())));
    assert_eq!(shown[3], (json!("Work"), json!(work.english())));
    let leaves = format!("Agent {} leaves", agent.agent_name);
    let counts = format!(
        "{} goals released, {} tasks canceled, {} planned tasks returned, {} requests withdrawn.",
        agent.goals_released,
        agent.tasks_canceled,
        agent.planned_tasks_returned,
        agent.requests_withdrawn
    );
    assert_eq!(shown[4], (json!(leaves), json!(counts)));
    Ok(())
}

async fn events(fixture: &Fixture, kind: &str, minimum: usize) -> anyhow::Result<Vec<Event>> {
    let wanted = |event: &Event| event.kind == kind;
    let events = wait_for_events(&fixture.database, minimum, wanted).await?;
    Ok(events.into_iter().filter(wanted).collect())
}

async fn approval_event(fixture: &Fixture, kind: &str, id: &str) -> anyhow::Result<Event> {
    let request = json!(id);
    let wanted =
        |event: &Event| event.kind == kind && event.metadata.get("request") == Some(&request);
    let events = wait_for_events(&fixture.database, 1, wanted).await?;
    Ok(events
        .into_iter()
        .find(wanted)
        .expect("the approval's event"))
}

/// The approval's event is the own call's, with the request and the asking agent named.
async fn assert_like_own(fixture: &Fixture, approved: Event, subject: &str) -> anyhow::Result<()> {
    let id = match Uuid::parse_str(subject) {
        Ok(id) => id,
        Err(_) => resolve_tenant_person_id(&fixture.state, &fixture.person, subject).await?,
    };
    // Setup writes the same kind of event about others, and earlier ones about this subject.
    let wanted = |event: &Event| {
        event.kind == approved.kind
            && event.id > approved.id
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    };
    let events = wait_for_events(&fixture.database, 1, wanted).await?;
    let own = events
        .into_iter()
        .find(wanted)
        .expect("the own call's event");
    assert_eq!(approved.operation, own.operation);
    assert_eq!(approved.actor, own.actor);
    assert_eq!(approved.metadata["asked_by"], json!(fixture.agent.agent()?));
    let mut unmarked = approved.metadata.clone();
    unmarked.retain(|name, _| name != "request" && name != "asked_by");
    assert!(
        unmarked.keys().eq(own.metadata.keys()),
        "{unmarked:?} {:?}",
        own.metadata
    );
    Ok(())
}
