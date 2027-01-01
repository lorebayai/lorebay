use std::sync::{Arc, Mutex};

use lorebay_core::{
    Caller, LibraryState, OrgRole, PageOptions, PersonChange, PersonDetails, PersonGrantChanges,
    PersonRequestStatus, RoleChange, TenantKind, WaitingRequestFilters, change_person_grants,
    change_person_with_role, leave_person, list_arrivals, list_waiting_requests,
    preview_person_departure, read_person_request_by_id, remove_person,
};
use lorebay_http::PageSizes;
use sea_orm::TransactionTrait;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::super::helpers::{
    Fixture, Gates, Pause, TENANT_ID, next_pid, wait_for_events, with_postgres, with_sqlite,
};
use super::host_kinds::{ask_outside, registered_routed, routed_kinds};
use super::questions::request_events;
use super::writes::person;

type RouteTarget = Arc<Mutex<Option<Option<Uuid>>>>;

fn set_route(target: &RouteTarget, person_id: Option<Uuid>) {
    *target.lock().unwrap() = Some(person_id);
}

async fn waiting_ids(state: &LibraryState, caller: &Caller) -> anyhow::Result<Vec<String>> {
    let page = PageOptions::new(None, None, PageSizes::default())?;
    let listed =
        list_waiting_requests(state, caller, page, WaitingRequestFilters::default(), None).await?;
    Ok(listed.items.into_iter().map(|item| item.id).collect())
}

async fn passed_events(
    fixture: &Fixture,
    request_id: &str,
    expected: usize,
) -> anyhow::Result<Vec<lorebay_core::Event>> {
    let id = Uuid::parse_str(request_id)?;
    wait_for_events(&fixture.database, expected, |event| {
        event.kind == "request.passed_on"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    })
    .await?;
    Ok(request_events(fixture)
        .await?
        .into_iter()
        .filter(|event| {
            event.kind == "request.passed_on"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id == id)
        })
        .collect())
}

async fn assert_passed(
    fixture: &Fixture,
    state: &LibraryState,
    request_id: &str,
    (old_waiter, new_waiter): (Option<&Caller>, &Caller),
    cause: &str,
) -> anyhow::Result<()> {
    let (read, _) = read_person_request_by_id(state, new_waiter, request_id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Pending);
    assert_eq!(
        read.details.waits_on.as_ref().map(|p| p.id.as_str()),
        Some(new_waiter.person_id.as_str())
    );
    assert!(
        waiting_ids(state, new_waiter)
            .await?
            .contains(&request_id.to_owned())
    );
    if let Some(old) = old_waiter {
        assert!(
            !waiting_ids(state, old)
                .await?
                .contains(&request_id.to_owned())
        );
    }
    let events = passed_events(fixture, request_id, 1).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].metadata["cause"], cause);
    assert_eq!(
        events[0].metadata["after"]["waits_on"],
        new_waiter.person_id
    );
    Ok(())
}

#[tokio::test]
async fn outside_request_passes_on_when_its_person_leaves_is_removed_or_changes_role() {
    with_postgres(async |fixture| passes_on_across_changes(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| passes_on_across_changes(fixture).await.unwrap()).await;
}

async fn passes_on_across_changes(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    let carol = person(fixture, "carol").await?;
    let dave = person(fixture, "dave").await?;
    let erin = person(fixture, "erin").await?;
    let routes_to: RouteTarget = Arc::default();
    let state = registered_routed(fixture, None, Arc::clone(&routes_to));
    let carol_id = Uuid::parse_str(&carol.person_id)?;

    let removed_req = ask_outside(&state, &fixture.agent, &bob).await?;
    let tx = fixture.database.begin().await?;
    let preview = preview_person_departure(&state, &tx, &fixture.person, &bob.person_id).await?;
    tx.rollback().await?;
    assert_eq!(preview.outside_requests, 1);
    set_route(&routes_to, Some(carol_id));
    state
        .run_write(async |w| remove_person(w, TENANT_ID, &bob.person_id).await)
        .await?;
    assert_passed(
        fixture,
        &state,
        &removed_req,
        (None, &carol),
        "person_removed",
    )
    .await?;

    let left_req = ask_outside(&state, &fixture.agent, &dave).await?;
    state
        .run_write(async |w| leave_person(w, TENANT_ID, &dave.person_id).await)
        .await?;
    assert_passed(fixture, &state, &left_req, (None, &carol), "person_left").await?;

    check_role_and_grant_changes(fixture, &state, &routes_to, (&erin, &carol, carol_id)).await
}

async fn check_role_and_grant_changes(
    fixture: &Fixture,
    state: &LibraryState,
    routes_to: &RouteTarget,
    (erin, carol, carol_id): (&Caller, &Caller, Uuid),
) -> anyhow::Result<()> {
    let erin_id = Uuid::parse_str(&erin.person_id)?;
    let role_req = ask_outside(state, &fixture.agent, erin).await?;
    set_route(routes_to, Some(erin_id));
    let promote = PersonChange::builder()
        .details(PersonDetails::new("erin".into(), "erin".into())?)
        .role(RoleChange::Changed {
            before: OrgRole::Member,
            after: OrgRole::Admin,
        })
        .build();
    state
        .run_write(async |w| change_person_with_role(w, TENANT_ID, &erin.person_id, promote).await)
        .await?;
    let (kept, _) = read_person_request_by_id(state, erin, &role_req).await?;
    assert_eq!(
        kept.details.waits_on.as_ref().map(|p| p.id.as_str()),
        Some(erin.person_id.as_str())
    );
    assert!(passed_events(fixture, &role_req, 0).await?.is_empty());

    set_route(routes_to, Some(carol_id));
    let demote = PersonChange::builder()
        .details(PersonDetails::new("erin".into(), "erin".into())?)
        .role(RoleChange::Changed {
            before: OrgRole::Admin,
            after: OrgRole::Member,
        })
        .build();
    state
        .run_write(async |w| change_person_with_role(w, TENANT_ID, &erin.person_id, demote).await)
        .await?;
    assert_passed(
        fixture,
        state,
        &role_req,
        (Some(erin), carol),
        "role_changed",
    )
    .await?;

    let grant_req = ask_outside(state, &fixture.agent, erin).await?;
    let grants = PersonGrantChanges::new(Some(Some("first".into())))?;
    state
        .run_write(async |w| {
            change_person_grants(w, TENANT_ID, TenantKind::Org, &erin.person_id, grants).await
        })
        .await?;
    assert_passed(
        fixture,
        state,
        &grant_req,
        (Some(erin), carol),
        "role_changed",
    )
    .await
}

#[tokio::test]
async fn outside_request_is_withdrawn_when_routing_names_nobody() {
    with_postgres(async |fixture| withdraws_when_nobody(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdraws_when_nobody(fixture).await.unwrap()).await;
}

async fn withdraws_when_nobody(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    let routes_to: RouteTarget = Arc::default();
    let state = registered_routed(fixture, None, Arc::clone(&routes_to));
    let req_id = ask_outside(&state, &fixture.agent, &bob).await?;
    list_arrivals(&state, &fixture.agent, None).await?;
    set_route(&routes_to, None);
    state
        .run_write(async |w| remove_person(w, TENANT_ID, &bob.person_id).await)
        .await?;

    let (read, _) = read_person_request_by_id(&state, &fixture.person, &req_id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        read.details.reason_code.as_deref(),
        Some("request_withdrawn.no_decider")
    );
    let parsed_req = Uuid::parse_str(&req_id)?;
    let asker = Uuid::parse_str(&fixture.person.person_id)?;
    let events = wait_for_events(&fixture.database, 1, |event| {
        event.kind == "request.withdrawn"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == parsed_req)
    })
    .await?;
    let withdrawn = events
        .iter()
        .find(|event| {
            event.kind == "request.withdrawn"
                && event
                    .refs
                    .record
                    .as_ref()
                    .is_some_and(|record| record.id == parsed_req)
        })
        .unwrap();
    assert_eq!(withdrawn.recipients, vec![asker]);
    let arrivals = list_arrivals(&state, &fixture.agent, None).await?;
    assert!(
        arrivals
            .items
            .iter()
            .any(|item| item.kind == "withdrawal" && item.request_id.as_deref() == Some(&req_id))
    );
    Ok(())
}

#[tokio::test]
async fn outside_request_passes_on_once_when_removal_and_role_change_race() {
    with_postgres(async |fixture| {
        fixture.space().await;
        let bob = person(fixture, "bob").await.unwrap();
        let carol = person(fixture, "carol").await.unwrap();
        let routes_to: RouteTarget = Arc::default();
        set_route(&routes_to, Some(Uuid::parse_str(&carol.person_id).unwrap()));
        let held = Pause::default();
        let first = registered_routed(fixture, Some(held.gate()), Arc::clone(&routes_to));
        let req_id = ask_outside(&first, &fixture.agent, &bob).await.unwrap();

        let bob_id = bob.person_id.clone();
        let changing = tokio::spawn(async move {
            let change = PersonChange::builder()
                .details(PersonDetails::new("bob".into(), "bob".into()).unwrap())
                .role(RoleChange::Changed {
                    before: OrgRole::Member,
                    after: OrgRole::Admin,
                })
                .build();
            first
                .run_write(async |w| change_person_with_role(w, TENANT_ID, &bob_id, change).await)
                .await
        });
        held.reached().await;

        let (report_pid, mut pid) = mpsc::unbounded_channel();
        let second = fixture.state_with(Gates {
            report_pid: Some(report_pid),
            request_kinds: routed_kinds(None, Arc::clone(&routes_to)),
            ..Gates::default()
        });
        let bob_id = bob.person_id.clone();
        let removing = tokio::spawn(async move {
            second
                .run_write(async |w| remove_person(w, TENANT_ID, &bob_id).await)
                .await
        });
        fixture.wait_for_lock(next_pid(&mut pid).await).await;
        held.release();

        changing.await.unwrap().unwrap();
        removing.await.unwrap().unwrap();

        let events = passed_events(fixture, &req_id, 1).await.unwrap();
        assert_eq!(events.len(), 1);
        let (read, _) = read_person_request_by_id(&fixture.state, &carol, &req_id)
            .await
            .unwrap();
        assert_eq!(
            read.details.waits_on.as_ref().map(|p| p.id.as_str()),
            Some(carol.person_id.as_str())
        );
    })
    .await;
}
