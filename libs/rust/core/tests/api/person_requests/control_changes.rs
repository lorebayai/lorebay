use std::sync::Arc;

use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_core::{
    ActorChannel, AgentDepartureInput, AgentMembershipEffect, AllowAll, Allowance,
    ApproveRequestOutcome, AskApproval, AskControlOperation, AskedRequest, Caller, CallerPolicy,
    CancelTaskInput, CheckpointHeadline, CreateStepUpInput, CreatedTask, DecisionBound,
    DecisionPages, DisplayNameChange, Entitlements, EntitlementsCapabilities, Event, FeedFilters,
    FeedPosition, FreedBytes, KnowledgeChanges, KnowledgeEntry, KnowledgeTarget, LibraryState,
    Limit, LimitSubject, NewCheckpoint, NewSpace, NewTask, PageOptions, PersonRequest,
    PersonRequestError, PersonRequestFilters, PersonRequestStatus, Preview, Refusal, RefusalKind,
    RequestApproval, RequestDecline, RequestNotificationRead, RequestWords, SpaceAccessError,
    SpaceChanges, SpaceError, SpaceHoldScope, SpaceInputError, SpaceRole, SpaceVisibility,
    StepUpTarget, StorageOrigin, StoreAsk, StoredReason, TaskCancelCode, TaskCancelReason,
    TaskResultDraft, TaskResultInput, TaskState, TenantKind, VersionedKnowledgeTarget,
    WaitingRequestFilters, WriteAsk, WriteOperation, WriteSubject, add_checkpoint, add_pin,
    agent_join_code, approve_request_in_namespace, ask_approval, ask_control_operation,
    cancel_task, change_knowledge_entry, change_space, change_space_hold, claim_task, create_space,
    create_step_up, decline_request, delete_knowledge_entry, end_agent_work, list_arrivals,
    list_feed, list_person_requests, list_waiting_requests, plan_task, read_person_request_by_id,
    read_space,
};
use lorebay_http::PageSizes;
use lorebay_messages::Message;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseExecutor, DatabaseTransaction, TransactionTrait};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::agent_file_stores::{finish_with_deliverables, uploaded_as};
use crate::catch_up::{flat_lines, index_feed};
use crate::declined_duplicates::RefuseReadTarget;
use crate::helpers::{notification_reads, with_local_blob_stores};

use super::super::helpers::{
    Fixture, Gates, SPACE, TENANT_ID, browser, change_space_member_role, target, title,
    wait_for_events, with_postgres, with_sqlite,
};
use super::super::knowledge::create as create_entry;
use super::super::space_hold::hold_for_review;
use super::writes::{member, person};

/// A Host that lets the tenant hold one private space, or a space one person besides its Owner.
#[derive(Clone, Copy)]
pub(super) enum OneMore {
    Person,
    PrivateSpace,
}

impl Entitlements for OneMore {
    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        async move {
            let subject = match ask.subject {
                Some(WriteSubject::ControlOperation {
                    operation: WriteOperation::AddMember | WriteOperation::ChangeSpace,
                    subject,
                }) => subject.copied(),
                subject => subject,
            };
            let (table, column, value, held) = match (self, subject) {
                (Self::Person, Some(WriteSubject::Person(_))) => ("member", "state", "active", 2),
                (
                    Self::PrivateSpace,
                    Some(WriteSubject::SpaceVisibility(SpaceVisibility::Private)),
                ) => ("space", "visibility", "private", 1),
                _ => return Ok(Allowance::Allowed),
            };
            let mut rows = Query::select()
                .column(Alias::new("id"))
                .from(Alias::new(table))
                .and_where(Expr::col(Alias::new(column)).eq(value))
                .to_owned();
            if matches!(self, Self::Person) {
                rows.and_where(Expr::col(Alias::new("agent_id")).is_null());
            }
            if transaction.query_all(&rows).await?.len() < held {
                return Ok(Allowance::Allowed);
            }
            let (code, sentence) = match self {
                Self::Person => ("test.people", "This plan holds two people in a space."),
                Self::PrivateSpace => ("test.private_spaces", "This plan holds one private space."),
            };
            Ok(Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Limit)
                    .code(code)
                    .sentence(Message::verbatim(sentence))
                    .build(),
            ))
        }
        .boxed()
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        AllowAll.audit_enabled(connection, tenant, at)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities::builder()
            .limits_shown(false)
            .operations(&[
                WriteOperation::AddMember,
                WriteOperation::AskApproval,
                WriteOperation::ChangeSpace,
            ] as &[_])
            .build()
    }

    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Vec<Limit>>> {
        AllowAll.limits(connection, subject)
    }

    fn preview<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Preview>> {
        AllowAll.preview(connection, ask)
    }

    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        AllowAll.check_store(transaction, store)
    }

    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        AllowAll.settle_store(transaction, store, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        AllowAll.free_bytes(transaction, freed, origin)
    }
}

#[tokio::test]
async fn approve_request_changes_space_when_agent_asked() {
    with_postgres(async |fixture| changes_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| changes_space(fixture).await.unwrap()).await;
}

async fn changes_space(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let wanted = json!({"name": "Crew", "about": "Ships it"});
    let id = ask_change(fixture, &fixture.agent, wanted).await?;
    let asked = request(fixture, &id).await?;
    let target = asked.details.target.expect("a space target");
    assert_eq!(
        (target.kind.as_str(), target.title.as_str()),
        ("space", "Team")
    );
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.name, "Team");

    approve(&step_up_state(fixture), &browser(&fixture.person), &id).await?;
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.name, "Crew");
    assert_eq!(space.about.as_deref(), Some("Ships it"));
    change_own_space(fixture, "Own").await?;
    let [approved, own] = space_changes(fixture, 2)
        .await?
        .try_into()
        .expect("two changes");
    assert_eq!(approved.operation, own.operation);
    assert_eq!(approved.actor, own.actor);
    assert_eq!(approved.metadata["request"], json!(id));
    assert_eq!(approved.metadata["asked_by"], json!(fixture.agent.agent()?));
    let mut unmarked = approved.metadata.clone();
    unmarked.retain(|name, _| name != "request" && name != "asked_by");
    assert!(unmarked.keys().eq(own.metadata.keys()));
    Ok(())
}

#[tokio::test]
async fn approve_request_rotates_join_code_when_agent_asked() {
    with_postgres(async |fixture| rotates_code(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| rotates_code(fixture).await.unwrap()).await;
}

async fn rotates_code(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let before = join_code(fixture).await?;
    let asked = ask(fixture, &fixture.agent, "rotate_join_code", json!({})).await?;
    let id = asked.request.details.id.clone();
    assert_eq!(join_code(fixture).await?, before);
    approve(&step_up_state(fixture), &browser(&fixture.person), &id).await?;
    let after = join_code(fixture).await?;
    assert_ne!(after, before);
    let arrivals = list_arrivals(&fixture.state, &fixture.agent, None).await?;
    let told = format!(
        "{}{}",
        serde_json::to_string(&request(fixture, &id).await?)?,
        serde_json::to_string(&arrivals)?
    );
    assert!(!told.contains(&after), "{told}");
    Ok(())
}

#[tokio::test]
async fn approve_request_archives_space_when_agent_asked() {
    with_postgres(async |fixture| archives(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| archives(fixture).await.unwrap()).await;
}

async fn archives(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let asked = ask(fixture, &fixture.agent, "archive_space", json!({})).await?;
    let id = asked.request.details.id;
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.state, "active");
    assert_resolved(&approve(&step_up_state(fixture), &browser(&fixture.person), &id).await?);
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.state, "archived");
    Ok(())
}

#[tokio::test]
async fn approve_request_refuses_agent_and_command_line_for_space_change() {
    with_postgres(async |fixture| refuses_others(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_others(fixture).await.unwrap()).await;
}

async fn refuses_others(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let id = ask_change(fixture, &fixture.agent, json!({"name": "Crew"})).await?;
    let relayed = RequestApproval {
        quote: Some("Yes.".into()),
        ..RequestApproval::default()
    };
    let error = fixture
        .state
        .run_write(async |w| approve_request_in_namespace(w, &fixture.agent, &id, relayed).await)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.relay_not_allowed");
    let declined: RequestDecline = serde_json::from_value(json!({"quote": "No."}))?;
    let error = fixture
        .state
        .run_write(async |w| decline_request(w, &fixture.agent, SPACE, &id, declined).await)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("withdraw_request"), "{error}");
    let command_line = Caller {
        channel: Some(ActorChannel::Cli),
        ..fixture.person.clone()
    };
    let error = approve(&fixture.state, &command_line, &id)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "caller.browser_only");
    let status = request(fixture, &id).await?.details.status;
    assert_eq!(status, PersonRequestStatus::Pending);
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.name, "Team");
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_when_person_lost_right() {
    with_postgres(async |fixture| refuses_demoted(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_demoted(fixture).await.unwrap()).await;
}

async fn refuses_demoted(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let (bob, agent) = lead_with_agent(fixture, "bob").await?;
    let id = ask_change(fixture, &agent, json!({"name": "Crew"})).await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Contributor,
    )
    .await?;
    let error = approve(&step_up_state(fixture), &browser(&bob), &id)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "access.role_not_allowed");
    let status = request(fixture, &id).await?.details.status;
    assert_eq!(status, PersonRequestStatus::Pending);
    Ok(())
}

#[tokio::test]
async fn approve_request_refuses_second_change_past_limit() {
    with_postgres(async |fixture| stops_at_limit(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| stops_at_limit(fixture).await.unwrap()).await;
}

async fn stops_at_limit(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    make_space(fixture, "Other", SpaceVisibility::Open).await?;
    fixture.join_agent(&fixture.agent, "other").await;
    let state = limited(fixture);
    let private = json!({"visibility": "private"});
    let mut ids = Vec::new();
    for space in [SPACE, "other"] {
        let asked = ask_in(&state, &fixture.agent, space, private.clone()).await?;
        ids.push(asked.request.details.id);
    }
    approve(&state, &browser(&fixture.person), &ids[0]).await?;
    let error = approve(&state, &browser(&fixture.person), &ids[1])
        .await
        .unwrap_err();
    assert_eq!(error.code(), "test.private_spaces");
    let status = request(fixture, &ids[1]).await?.details.status;
    assert_eq!(status, PersonRequestStatus::Pending);
    let other = read_space(&fixture.state, &fixture.person, "other").await?;
    assert_eq!(other.visibility, Some(SpaceVisibility::Open));
    Ok(())
}

#[tokio::test]
async fn ask_approval_raises_nothing_when_change_is_past_limit() {
    with_postgres(async |fixture| refuses_past_limit(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_past_limit(fixture).await.unwrap()).await;
}

async fn refuses_past_limit(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    make_space(fixture, "Other", SpaceVisibility::Private).await?;
    let state = limited(fixture);
    let private = json!({"visibility": "private"});
    let error = ask_in(&state, &fixture.agent, SPACE, private)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "test.private_spaces");
    assert_eq!(error.to_string(), "This plan holds one private space.");
    assert!(open_requests(fixture).await?.is_empty());
    let plain = json!({"to": fixture.person.person_id, "action": "Archive the plan"});
    let plain: AskApproval = serde_json::from_value(plain)?;
    state
        .run_write(async |w| ask_approval(w, &fixture.agent, SPACE, plain).await)
        .await?;
    let tenant = &fixture.person.tenant_id;
    hold_for_review(&fixture.state, tenant, SpaceHoldScope::Tenant).await?;
    let private = json!({"visibility": "private"});
    let error = ask_in(&state, &fixture.agent, SPACE, private)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "space.held");
    Ok(())
}

pub(super) async fn disconnect(fixture: &Fixture, agent: &Caller, now: i64) -> anyhow::Result<()> {
    let departure = AgentDepartureInput {
        agent_id: agent.agent()?.into(),
        space_id: None,
        cause: "agent_disconnected".into(),
        reason: StoredReason::Words("Disconnected".into()),
        actor_id: None,
        now,
        membership: AgentMembershipEffect::Remove,
    };
    fixture
        .state
        .run_write(async |write| {
            let operation = WriteOperation::DisconnectAgent;
            write
                .begin_operation(&fixture.person, operation, lorebay_core::CallTarget::None)
                .await??;
            let effects = end_agent_work(write, TENANT_ID, &departure).await?;
            write.record(operation, TENANT_ID, Vec::new());
            write.record_departure(&effects)?;
            Ok::<_, anyhow::Error>(())
        })
        .await
}

#[tokio::test]
async fn disconnect_tells_child_holder_its_parent_was_canceled() {
    with_postgres(assert_child_holder_notified).await;
    with_sqlite(async |fixture, _| assert_child_holder_notified(fixture).await).await;
}

async fn assert_child_holder_notified(fixture: &Fixture) {
    fixture.space().await;
    let parent = fixture.task("Close quarter").await;
    let state = &fixture.state;
    let input = NewTask::builder().title(title("Send report")).build();
    let child = state
        .run_write(async |w| {
            plan_task(w, &fixture.agent, SPACE, parent.task_id.expose(), input).await
        })
        .await
        .unwrap();
    let worker = fixture.agent_named(&fixture.person, "Bookkeeper").await;
    state
        .run_write(async |w| claim_task(w, &worker, target(&child)).await)
        .await
        .unwrap();
    list_arrivals(state, &worker, None).await.unwrap();

    let now = lorebay_types::now_millis().unwrap();
    disconnect(fixture, &fixture.agent, now).await.unwrap();

    let arrived = list_arrivals(state, &worker, None).await.unwrap();
    let notices: Vec<_> = arrived
        .items
        .iter()
        .filter(|item| item.kind == "upstream_canceled")
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].key.as_deref(), Some(child.key.as_str()));
    assert_eq!(fixture.read(&child).await.task.state, TaskState::Working);
}

#[tokio::test]
async fn ask_approval_raises_nothing_when_person_may_not_change_space() {
    with_postgres(async |fixture| refuses_asks(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_asks(fixture).await.unwrap()).await;
}

async fn refuses_asks(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let bob = person(fixture, "bob").await?;
    member(fixture, "bob", SpaceRole::Contributor).await?;
    let contributor = fixture.agent_named(&bob, "Bob agent").await;
    let personal = Caller {
        tenant_kind: TenantKind::Personal,
        ..fixture.agent.clone()
    };
    let error = ask(
        fixture,
        &contributor,
        "change_space",
        json!({"name": "Crew"}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "access.role_not_allowed");
    refuses_erasure_ask(fixture, &contributor).await?;
    for role in [SpaceRole::Contributor, SpaceRole::Viewer] {
        change_space_member_role(&fixture.state, &fixture.person, SPACE, "bob", role).await?;
        let error = ask(fixture, &contributor, "archive_space", json!({})).await;
        let owners = SpaceRole::Owner;
        assert!(
            matches!(&error, Err(PersonRequestError::Access(
                SpaceAccessError::MemberRoleRequired { role, .. })) if *role == owners),
            "{error:?}"
        );
    }
    let hidden = json!({"visibility": "private"});
    let error = ask(fixture, &personal, "change_space", hidden)
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        PersonRequestError::Space(SpaceError::Input(SpaceInputError::PersonalVisibility))
    ));
    let unset = json!({"name": null, "slug": "crew"});
    let error = ask(fixture, &fixture.agent, "change_space", unset)
        .await
        .unwrap_err();
    assert_eq!(error.code(), "validation.failed");
    for operation in ["restore_space", "delete_space"] {
        let error = ask(fixture, &contributor, operation, json!({}))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "caller.person_only", "{operation}");
    }
    assert!(open_requests(fixture).await?.is_empty());
    Ok(())
}

async fn refuses_erasure_ask(fixture: &Fixture, contributor: &Caller) -> anyhow::Result<()> {
    let entry = create_entry(
        &fixture.state,
        &fixture.person,
        "Guide",
        "Summary",
        "Private text",
    )
    .await?;
    change_space_member_role(
        &fixture.state,
        &fixture.person,
        SPACE,
        "bob",
        SpaceRole::Admin,
    )
    .await?;
    let error = ask(
        fixture,
        contributor,
        "erase_knowledge",
        json!({"entry":entry.id,"name":"Guide"}),
    )
    .await
    .unwrap_err();
    assert_eq!(error.code(), "access.role_not_allowed");
    Ok(())
}

#[tokio::test]
async fn erase_approval_hides_identity_where_entry_reads_are_denied() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (entry, id) = pending_milk_erase(fixture).await;
        let policy = Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: entry.id.clone(),
            agent_only: false,
        });
        let denied = step_up_state_with(
            fixture,
            Gates {
                caller_policy: Some(policy.clone()),
                ..Gates::default()
            },
        );
        let owner = browser(&fixture.person);
        let request_id = id.parse().unwrap();
        let visible = format!("Erase Milk ({}, in Dairy) for good", entry.key);
        let general = "Erase the Knowledge entry for good";

        assert_eq!(erase_title(&denied, &owner, &id).await, general);
        assert_notification_title(fixture, (&AllowAll, &owner), request_id, &visible).await;
        assert_notification_title(fixture, (policy.as_ref(), &owner), request_id, general).await;
        index_feed(fixture, 1, |record| record.id == request_id).await;
        assert_feed_erase_title(&fixture.state, &owner, "Asked to approve", &visible).await;
        assert_feed_erase_title(&denied, &owner, "Asked to approve", general).await;

        assert_resolved(&approve(&step_up_state(fixture), &owner, &id).await.unwrap());
        assert_eq!(erase_title(&denied, &owner, &id).await, general);
        index_feed(fixture, 2, |record| record.id == request_id).await;
        assert_feed_erase_title(&fixture.state, &owner, "Approved", &visible).await;
        assert_feed_erase_title(&denied, &owner, "Approved", general).await;
    })
    .await;
}

#[tokio::test]
async fn pending_erase_approval_names_the_removed_entry() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (entry, id) = pending_milk_erase(fixture).await;
        let owner = browser(&fixture.person);
        let target =
            VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(entry.id).unwrap(), 1)
                .unwrap();
        fixture
            .state
            .run_write(async |write| delete_knowledge_entry(write, &owner, SPACE, target).await)
            .await
            .unwrap();
        assert_eq!(
            erase_title(&fixture.state, &owner, &id).await,
            format!("Erase Milk ({}, in Dairy) for good", entry.key)
        );
        assert_resolved(&approve(&step_up_state(fixture), &owner, &id).await.unwrap());
    })
    .await;
}

#[tokio::test]
async fn proposal_erase_approval_names_entry_and_gates_reads() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let owner = browser(&fixture.person);
        let pending = super::submit(&fixture.state, &fixture.person, "Dairy/Milk")
            .await
            .unwrap()
            .person_request;
        super::relays::decline(&fixture.state, &owner, SPACE, &pending.details.id).await;
        let child = &pending.details.proposals[0];
        let entry_id = child.target.id.clone();
        let key = child.target.key.as_deref().unwrap();
        let id = ask(
            fixture,
            &fixture.agent,
            "erase_knowledge",
            json!({"proposal": child.id, "name": "Milk"}),
        )
        .await
        .unwrap()
        .request
        .details
        .id;
        let policy = Arc::new(RefuseReadTarget {
            operation: "get_knowledge",
            target: entry_id,
            agent_only: false,
        });
        let denied = step_up_state_with(
            fixture,
            Gates {
                caller_policy: Some(policy.clone()),
                ..Gates::default()
            },
        );
        let request_id = id.parse().unwrap();
        let visible = format!("Erase Milk ({key}, in Dairy) for good");
        let general = "Erase the Knowledge entry for good";

        assert_eq!(erase_title(&fixture.state, &owner, &id).await, visible);
        assert_eq!(erase_title(&denied, &owner, &id).await, general);
        assert_notification_title(fixture, (&AllowAll, &owner), request_id, &visible).await;
        assert_notification_title(fixture, (policy.as_ref(), &owner), request_id, general).await;
        index_feed(fixture, 1, |record| record.id == request_id).await;
        assert_feed_erase_title(&fixture.state, &owner, "Asked to approve", &visible).await;
        assert_feed_erase_title(&denied, &owner, "Asked to approve", general).await;

        assert_resolved(&approve(&step_up_state(fixture), &owner, &id).await.unwrap());
        assert_eq!(erase_title(&fixture.state, &owner, &id).await, visible);
        assert_eq!(erase_title(&denied, &owner, &id).await, general);
        index_feed(fixture, 2, |record| record.id == request_id).await;
        assert_feed_erase_title(&fixture.state, &owner, "Approved", &visible).await;
        assert_feed_erase_title(&denied, &owner, "Approved", general).await;
    })
    .await;
}

#[tokio::test]
async fn approved_version_erase_keeps_recorded_receipt_title() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        fixture.space().await;
        let owner = browser(&fixture.person);
        let entry = create_entry(
            &fixture.state,
            &fixture.person,
            "Dairy/milk",
            "Summary",
            "# milk",
        )
        .await
        .unwrap();
        update_entry(fixture, &owner, &entry.id, "# Milk").await;
        let id = ask(
            fixture,
            &fixture.agent,
            "erase_knowledge",
            json!({"entry": entry.id, "version": 2, "name": "Milk"}),
        )
        .await
        .unwrap()
        .request
        .details
        .id;
        let request_id: Uuid = id.parse().unwrap();
        let expected = format!("Erase v2 of Milk ({}, in Dairy) for good", entry.key);
        assert_eq!(erase_title(&fixture.state, &owner, &id).await, expected);

        assert_resolved(&approve(&step_up_state(fixture), &owner, &id).await.unwrap());
        assert_eq!(erase_title(&fixture.state, &owner, &id).await, expected);
        move_entry_to(fixture, &owner, &entry.id, "Pantry/Oat milk").await;
        assert_eq!(erase_title(&fixture.state, &owner, &id).await, expected);
        index_feed(fixture, 2, |record| record.id == request_id).await;
        assert_feed_erase_title(&fixture.state, &owner, "Approved", &expected).await;
    })
    .await;
}

async fn move_entry_to(fixture: &Fixture, owner: &Caller, entry_id: &str, to: &str) {
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::from_reference(entry_id.to_owned()).unwrap(),
        1,
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::move_knowledge_entry(write, owner, SPACE, target, to.to_owned()).await
        })
        .await
        .unwrap();
}

async fn update_entry(fixture: &Fixture, owner: &Caller, entry_id: &str, body: &str) {
    let target = VersionedKnowledgeTarget::new(
        KnowledgeTarget::from_reference(entry_id.to_owned()).unwrap(),
        1,
    )
    .unwrap();
    let changes = lorebay_core::KnowledgeChanges::new(
        None,
        lorebay_core::DisplayNameChange::Keep,
        None,
        Some(body.to_owned()),
        None,
    )
    .unwrap();
    fixture
        .state
        .run_write(async |write| {
            lorebay_core::change_knowledge_entry(write, owner, SPACE, target, changes).await
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn pending_erase_approval_omits_short_link_on_removed_entry() {
    with_local_blob_stores(async |store| {
        let fixture = &store.fixture;
        let (entry, erase_id) = pending_milk_erase(fixture).await;
        let owner = browser(&fixture.person);
        let proposal_id = declined_change_on_entry(fixture, &owner, &entry.id).await;
        let target =
            VersionedKnowledgeTarget::new(KnowledgeTarget::from_reference(entry.id).unwrap(), 1)
                .unwrap();
        fixture
            .state
            .run_write(async |write| delete_knowledge_entry(write, &owner, SPACE, target).await)
            .await
            .unwrap();

        let (record, _) = read_person_request_by_id(&fixture.state, &owner, &erase_id)
            .await
            .unwrap();
        assert!(record.details.target.unwrap().short_link.is_none());

        let page = list_person_requests(
            &fixture.state,
            &owner,
            SPACE,
            PageOptions::new(None, None, PageSizes::default()).unwrap(),
            PersonRequestFilters::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        for id in [erase_id, proposal_id] {
            let item = page.items.iter().find(|item| item.id == id).unwrap();
            assert!(item.target.as_ref().unwrap().short_link.is_none(), "{id}");
        }
    })
    .await;
}

async fn declined_change_on_entry(fixture: &Fixture, owner: &Caller, entry_id: &str) -> String {
    let proposal = fixture
        .state
        .run_write(async |write| {
            lorebay_core::submit_person_request(
                write,
                &fixture.person,
                lorebay_core::PersonRequestSource::Space(SPACE),
                lorebay_core::PersonRequestContent::Change {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::from_reference(entry_id.to_owned()).unwrap(),
                        1,
                    )
                    .unwrap(),
                    changes: lorebay_core::KnowledgeChanges::new(
                        None,
                        lorebay_core::DisplayNameChange::Keep,
                        None,
                        Some("Updated".to_owned()),
                        None,
                    )
                    .unwrap(),
                    rationale: None,
                },
            )
            .await
        })
        .await
        .unwrap()
        .person_request;
    super::relays::decline(&fixture.state, owner, SPACE, &proposal.details.id).await;
    proposal.details.id
}

async fn pending_milk_erase(fixture: &Fixture) -> (KnowledgeEntry, String) {
    fixture.space().await;
    let entry = create_entry(
        &fixture.state,
        &fixture.person,
        "Dairy/Milk",
        "Summary",
        "Stock",
    )
    .await
    .unwrap();
    let request = ask(
        fixture,
        &fixture.agent,
        "erase_knowledge",
        json!({"entry":entry.id,"name":"Milk"}),
    )
    .await
    .unwrap();
    (entry, request.request.details.id)
}

async fn erase_title(state: &LibraryState, owner: &Caller, id: &str) -> String {
    let (record, _) = read_person_request_by_id(state, owner, id).await.unwrap();
    let Some(RequestWords::Approval(words)) = record.details.words else {
        panic!("Expected an approval")
    };
    words.action
}

async fn assert_notification_title(
    fixture: &Fixture,
    reader: (&dyn CallerPolicy, &Caller),
    id: Uuid,
    title: &str,
) {
    let reads = notification_reads(fixture, reader, &[id]).await.unwrap();
    let Some(RequestNotificationRead::Open(facts)) = reads.get(&id) else {
        panic!("{reads:?}");
    };
    assert_eq!(facts.words, title);
}

async fn assert_feed_erase_title(state: &LibraryState, reader: &Caller, action: &str, title: &str) {
    let page = list_feed(
        state,
        reader,
        "team",
        FeedFilters::default(),
        FeedPosition::default(),
    )
    .await
    .unwrap();
    let lines: Vec<_> = page
        .items
        .iter()
        .flat_map(|card| flat_lines(&card.lines))
        .collect();
    let expected = format!("{action} “{title}”");
    assert!(lines.iter().any(|line| line.text == expected), "{lines:?}");
}

#[tokio::test]
async fn approve_request_withdraws_change_already_made() {
    with_postgres(async |fixture| withdraws_made(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| withdraws_made(fixture).await.unwrap()).await;
}

async fn withdraws_made(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let id = ask_change(fixture, &fixture.agent, json!({"name": "Crew"})).await?;
    let state = step_up_state(fixture);
    let person = browser_session(&fixture.person);
    create_approval_step_up(&state, &person, &id).await?;
    let changes = SpaceChanges::new(Some("Crew".into()), None, None, None, None)?;
    fixture
        .state
        .run_write(async |w| change_space(w, &person, SPACE, changes).await)
        .await?;

    let outcome = approve(&state, &person, &id).await?;
    let ApproveRequestOutcome::Withdrawn(decided) = outcome else {
        panic!("{outcome:?}");
    };
    let reason = decided.request.details.reason.as_deref();
    let made_none = "No change was made. Crew already has these settings.";
    assert_eq!(reason, Some(made_none));
    let catalogs = &fixture.state.settings().catalogs;
    let values = decided.request.details.reason_values.unwrap();
    let locale = catalogs.negotiate(["qaa"].into_iter(), 1).unwrap();
    let words = catalogs.stored("work_end.no_change", values.as_object().unwrap());
    assert!(words.render(&locale).unwrap().contains("[qaa] Crew"));
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_when_setting_changed_since_read() {
    with_postgres(async |fixture| refuses_new_setting(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_new_setting(fixture).await.unwrap()).await;
}

async fn refuses_new_setting(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let id = ask_change(fixture, &fixture.agent, json!({"name": "Crew"})).await?;
    let person = browser(&fixture.person);
    let preview = read_preview(&fixture.state, &person, &id).await;
    let changes = SpaceChanges::new(Some("Squad".into()), None, None, None, None)?;
    fixture
        .state
        .run_write(async |w| change_space(w, &person, SPACE, changes).await)
        .await?;

    let error = approve_as_read(&step_up_state(fixture), &person, (&id, preview))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.preview_changed");
    assert!(error.to_string().contains("Name: Squad → Crew"), "{error}");
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.name, "Squad");
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_when_erasure_takes_more_than_read() {
    with_postgres(async |fixture| refuses_new_version(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_new_version(fixture).await.unwrap()).await;
}

async fn refuses_new_version(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state = step_up_state(fixture);
    let owner = &fixture.person;
    let entry = create_entry(&state, owner, "Guide", "Summary", "Private text").await?;
    let arguments = json!({"entry":entry.id,"name":"Guide"});
    let asked = ask(fixture, &fixture.agent, "erase_knowledge", arguments).await?;
    let id = asked.request.details.id;
    let person = browser(owner);
    let preview = read_preview(&state, &person, &id).await;
    publish(fixture, &entry.id, (1, "More text")).await?;

    let error = approve_as_read(&state, &person, (&id, preview))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.preview_changed");
    assert!(error.to_string().contains("Versions: 2"), "{error}");
    Ok(())
}

#[tokio::test]
async fn approve_request_erases_version_when_another_was_published_since_read() {
    with_postgres(async |fixture| erases_read_version(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| erases_read_version(fixture).await.unwrap()).await;
}

async fn erases_read_version(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state = step_up_state(fixture);
    let owner = &fixture.person;
    let entry = create_entry(&state, owner, "Guide", "Summary", "Private text").await?;
    publish(fixture, &entry.id, (1, "More text")).await?;
    let arguments = json!({"entry":entry.id,"name":"Guide","version":1});
    let asked = ask(fixture, &fixture.agent, "erase_knowledge", arguments).await?;
    let id = asked.request.details.id;
    let person = browser(owner);
    let preview = read_preview(&state, &person, &id).await;
    publish(fixture, &entry.id, (2, "Latest text")).await?;

    assert_resolved(&approve_as_read(&state, &person, (&id, preview)).await?);
    Ok(())
}

async fn publish(fixture: &Fixture, entry: &str, (base, text): (i64, &str)) -> anyhow::Result<()> {
    let text = Some(text.into());
    let changes = KnowledgeChanges::new(None, DisplayNameChange::Keep, None, text, None)?;
    let found = KnowledgeTarget::from_reference(entry.to_string())?;
    let target = VersionedKnowledgeTarget::new(found, base)?;
    let owner = &fixture.person;
    fixture
        .state
        .run_write(async |w| change_knowledge_entry(w, owner, SPACE, target, changes).await)
        .await?;
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_when_the_entry_to_erase_was_renamed_since_read() {
    with_postgres(async |fixture| refuses_renamed_entry(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_renamed_entry(fixture).await.unwrap()).await;
}

async fn refuses_renamed_entry(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let state = step_up_state(fixture);
    let owner = &fixture.person;
    let entry = create_entry(&state, owner, "Guide", "Summary", "Private text").await?;
    let arguments = json!({"entry":entry.id,"name":"Guide"});
    let asked = ask(fixture, &fixture.agent, "erase_knowledge", arguments).await?;
    let id = asked.request.details.id;
    let person = browser(owner);
    let preview = read_preview(&state, &person, &id).await;
    rename_entry(fixture, &entry.id, "Handbook").await?;

    let error = approve_as_read(&state, &person, (&id, preview))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.preview_changed");
    assert!(error.to_string().contains("Erases: Handbook"), "{error}");
    let preview = read_preview(&state, &person, &id).await;
    assert_resolved(&approve_as_read(&state, &person, (&id, preview)).await?);
    Ok(())
}

#[tokio::test]
async fn approve_request_refusal_omits_the_entry_name_where_entry_reads_are_denied() {
    with_postgres(async |fixture| refuses_unreadable_entry(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_unreadable_entry(fixture).await.unwrap()).await;
}

async fn refuses_unreadable_entry(fixture: &Fixture) -> anyhow::Result<()> {
    let (entry, id) = pending_milk_erase(fixture).await;
    let policy = Arc::new(RefuseReadTarget {
        operation: "get_knowledge",
        target: entry.id.clone(),
        agent_only: false,
    });
    let denied = step_up_state_with(
        fixture,
        Gates {
            caller_policy: Some(policy),
            ..Gates::default()
        },
    );
    let person = browser(&fixture.person);
    let read = read_preview(&denied, &person, &id).await;
    rename_entry(fixture, &entry.id, "Cream").await?;

    for preview in [Some("{}".to_owned()), read] {
        let error = approve_as_read(&denied, &person, (&id, preview))
            .await
            .unwrap_err();
        assert_eq!(error.code(), "request.preview_changed");
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("Cream"), "{shown}");
        assert!(!shown.contains("Milk"), "{shown}");
    }
    Ok(())
}

async fn rename_entry(fixture: &Fixture, entry: &str, name: &str) -> anyhow::Result<()> {
    let renamed = DisplayNameChange::Set(name.to_owned());
    let changes = KnowledgeChanges::new(None, renamed, None, None, None)?;
    let found = KnowledgeTarget::from_reference(entry.to_owned())?;
    let target = VersionedKnowledgeTarget::new(found, 1)?;
    let owner = &fixture.person;
    fixture
        .state
        .run_write(async |w| change_knowledge_entry(w, owner, SPACE, target, changes).await)
        .await?;
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_without_preview() {
    with_postgres(async |fixture| refuses_no_preview(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_no_preview(fixture).await.unwrap()).await;
}

async fn refuses_no_preview(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let asked = ask(fixture, &fixture.agent, "archive_space", json!({})).await?;
    let id = asked.request.details.id;
    let person = browser(&fixture.person);

    let error = approve_as_read(&step_up_state(fixture), &person, (&id, None))
        .await
        .unwrap_err();
    let field = match &error {
        PersonRequestError::Validation { field, .. } => Some(*field),
        _ => None,
    };
    assert_eq!(field, Some("preview"), "{error}");
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.state, "active");
    Ok(())
}

#[tokio::test]
async fn approve_request_is_refused_when_work_started_since_read() {
    with_postgres(async |fixture| refuses_new_work(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| refuses_new_work(fixture).await.unwrap()).await;
}

async fn refuses_new_work(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let asked = ask(fixture, &fixture.agent, "archive_space", json!({})).await?;
    let id = asked.request.details.id;
    let person = browser(&fixture.person);
    let preview = read_preview(&fixture.state, &person, &id).await;
    fixture.task("Draft the release note").await;

    let error = approve_as_read(&step_up_state(fixture), &person, (&id, preview))
        .await
        .unwrap_err();
    assert_eq!(error.code(), "request.preview_changed");
    assert!(error.to_string().contains("Tasks to cancel: 1"), "{error}");
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    assert_eq!(space.state, "active");
    Ok(())
}

#[tokio::test]
async fn approve_request_archives_space_when_work_ended_since_read() {
    with_postgres(async |fixture| archives_less(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| archives_less(fixture).await.unwrap()).await;
}

async fn archives_less(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let task = fixture.task("Draft the release note").await;
    let asked = ask(fixture, &fixture.agent, "archive_space", json!({})).await?;
    let id = asked.request.details.id;
    let person = browser(&fixture.person);
    let preview = read_preview(&fixture.state, &person, &id).await;
    let cancel = CancelTaskInput {
        reason: TaskCancelReason::Agent {
            code: TaskCancelCode::Stopped,
            words: "Stopped".to_owned().try_into()?,
            of: None,
        },
        side_effects: None,
        confirm: true,
    };
    fixture
        .state
        .run_write(async |w| cancel_task(w, &fixture.agent, target(&task), cancel).await)
        .await?;

    assert_resolved(&approve_as_read(&step_up_state(fixture), &person, (&id, preview)).await?);
    Ok(())
}

#[tokio::test]
async fn read_request_shows_settings_as_they_are_and_would_be() {
    with_postgres(async |fixture| shows_settings(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shows_settings(fixture).await.unwrap()).await;
}

async fn shows_settings(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let private = (Some(SpaceVisibility::Private), None, None);
    let changes = SpaceChanges::with_access(None, None, None, (None, None), private)?;
    let person = browser(&fixture.person);
    fixture
        .state
        .run_write(async |w| change_space(w, &person, SPACE, changes).await)
        .await?;
    let opened = json!({"visibility": "open", "joining_role": "admin"});
    let id = ask_change(fixture, &fixture.agent, opened).await?;
    let words = serde_json::to_value(request(fixture, &id).await?.details.words)?;
    assert_eq!(
        words["values"],
        json!([
            {"name": "Who can find the space", "value": "Private → Open"},
            {"name": "People who join", "value": "Contributor → Admin"},
            {"name": "Who can join", "value": "Anyone in the organization can find this space \
                and join it. Those who join get the Admin role."}
        ])
    );
    Ok(())
}

#[tokio::test]
async fn read_request_promises_no_joining_role_when_change_sets_none() {
    with_postgres(async |fixture| promises_no_role(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| promises_no_role(fixture).await.unwrap()).await;
}

async fn promises_no_role(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let private = (Some(SpaceVisibility::Private), None, None);
    let changes = SpaceChanges::with_access(None, None, None, (None, None), private)?;
    let person = browser(&fixture.person);
    fixture
        .state
        .run_write(async |w| change_space(w, &person, SPACE, changes).await)
        .await?;
    let id = ask_change(fixture, &fixture.agent, json!({"visibility": "open"})).await?;
    let words = serde_json::to_value(request(fixture, &id).await?.details.words)?;
    let line = words["values"][1]["value"].as_str().unwrap_or_default();
    assert!(
        line.ends_with("the role the space gives when they join, now Contributor."),
        "{line}"
    );
    Ok(())
}

#[tokio::test]
async fn read_request_shows_every_asked_setting_when_it_already_holds() {
    with_postgres(async |fixture| shows_every_setting(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| shows_every_setting(fixture).await.unwrap()).await;
}

async fn shows_every_setting(fixture: &Fixture) -> anyhow::Result<()> {
    fixture.space().await;
    let about = Some(Some("None".into()));
    let changes = SpaceChanges::new(None, about, None, None, None)?;
    let person = browser(&fixture.person);
    fixture
        .state
        .run_write(async |w| change_space(w, &person, SPACE, changes).await)
        .await?;
    let asked = json!({"about": null, "visibility": "open"});
    let id = ask_change(fixture, &fixture.agent, asked).await?;
    let words = serde_json::to_value(request(fixture, &id).await?.details.words)?;
    assert_eq!(
        words["values"],
        json!([
            {"name": "About", "value": "“None” → None"},
            {"name": "Who can find the space", "value": "Open → Open"}
        ])
    );
    Ok(())
}

async fn check_in_with_result(f: &Fixture, task: &CreatedTask) {
    let draft = TaskResultDraft::builder().headline(Some("Draft".to_owned()));
    let checkpoint = NewCheckpoint::builder()
        .headline(CheckpointHeadline::try_from("Draft ready".to_owned()).unwrap())
        .body(None)
        .steps(None)
        .result(Some(TaskResultInput::try_new(draft.build()).unwrap()))
        .build();
    f.state
        .run_write(async |w| add_checkpoint(w, &f.agent, target(task), checkpoint).await)
        .await
        .unwrap();
}

/// Asks to delete each file's first version while the tenant holds agent changes for review.
async fn ask_held_deletions<const N: usize>(f: &Fixture, asks: [(&str, &str); N]) -> [String; N] {
    hold_for_review(&f.state, TENANT_ID, SpaceHoldScope::Tenant)
        .await
        .unwrap();
    let mut ids = [const { String::new() }; N];
    for (id, (file, reason)) in ids.iter_mut().zip(asks) {
        let arguments = json!({"file": file, "version": 1, "reason": reason});
        let asked = ask(f, &f.agent, "delete_file", arguments).await.unwrap();
        *id = asked.request.details.id;
    }
    change_space_hold(&f.state, TENANT_ID, SpaceHoldScope::Tenant, None)
        .await
        .unwrap();
    ids
}

async fn ask(
    fixture: &Fixture,
    agent: &Caller,
    operation: &str,
    arguments: Value,
) -> Result<AskedRequest, PersonRequestError> {
    ask_on(&fixture.state, agent, SPACE, (operation, arguments)).await
}

async fn ask_in(
    state: &LibraryState,
    agent: &Caller,
    space: &str,
    arguments: Value,
) -> Result<AskedRequest, PersonRequestError> {
    ask_on(state, agent, space, ("change_space", arguments)).await
}

pub(super) async fn ask_on(
    state: &LibraryState,
    agent: &Caller,
    space: &str,
    (operation, arguments): (&str, Value),
) -> Result<AskedRequest, PersonRequestError> {
    let input = json!({"operation": operation, "arguments": arguments});
    let input: AskControlOperation = serde_json::from_value(input).map_err(anyhow::Error::from)?;
    state
        .run_write(async |write| ask_control_operation(write, agent, Some(space), input).await)
        .await
}

async fn ask_change(
    fixture: &Fixture,
    agent: &Caller,
    arguments: Value,
) -> Result<String, PersonRequestError> {
    let asked = ask(fixture, agent, "change_space", arguments).await?;
    Ok(asked.request.details.id)
}

pub(crate) fn step_up_state(fixture: &Fixture) -> LibraryState {
    step_up_state_with(fixture, Gates::default())
}

pub(crate) fn step_up_state_with(fixture: &Fixture, mut gates: Gates) -> LibraryState {
    gates.decision_pages = DecisionPages {
        step_up: true,
        ..gates.decision_pages
    };
    if gates.personal_context_erasure.is_none() {
        gates.personal_context_erasure = Some(fixture.personal_context_erasure.clone());
    }
    fixture.state_with(gates)
}

pub(crate) fn browser_session(caller: &Caller) -> Caller {
    if caller.channel == Some(ActorChannel::Web) && caller.person_sign_in_id.is_some() {
        caller.clone()
    } else {
        Caller {
            channel: Some(ActorChannel::Web),
            person_sign_in_id: Some(Uuid::now_v7().to_string()),
            ..caller.clone()
        }
    }
}

pub(crate) async fn create_approval_step_up(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
) -> Result<(), PersonRequestError> {
    let request_id = Uuid::parse_str(id).map_err(|_| PersonRequestError::NotFound)?;
    state
        .run_write(async |write| {
            create_step_up(
                write,
                caller,
                CreateStepUpInput::builder()
                    .request_id(request_id)
                    .goal_id(None)
                    .target(StepUpTarget::Approval)
                    .build(),
            )
            .await
        })
        .await?;
    Ok(())
}

pub(crate) async fn approve(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let preview = read_preview(state, caller, id).await;
    approve_as_read(state, caller, (id, preview)).await
}

/// Approves as a page that read `preview` earlier would.
pub(crate) async fn approve_as_read(
    state: &LibraryState,
    caller: &Caller,
    (id, preview): (&str, Option<String>),
) -> Result<ApproveRequestOutcome, PersonRequestError> {
    let caller = if caller.channel == Some(ActorChannel::Web) && caller.person_sign_in_id.is_none()
    {
        Caller {
            person_sign_in_id: Some(Uuid::now_v7().to_string()),
            ..caller.clone()
        }
    } else {
        caller.clone()
    };
    if caller.channel == Some(ActorChannel::Web) && state.settings().decision_pages.step_up {
        let _ = create_approval_step_up(state, &caller, id).await;
    }
    let input = RequestApproval {
        preview,
        ..RequestApproval::default()
    };
    state
        .run_write(async |write| approve_request_in_namespace(write, &caller, id, input).await)
        .await
}

/// The preview of the change as `caller`'s waiting list words it now.
pub(super) async fn read_preview(
    state: &LibraryState,
    caller: &Caller,
    id: &str,
) -> Option<String> {
    let page = PageOptions::new(None, None, PageSizes::default()).ok()?;
    let filters = WaitingRequestFilters::default();
    let waiting = list_waiting_requests(state, caller, page, filters, None)
        .await
        .ok()?;
    let item = waiting.items.into_iter().find(|item| item.id == id)?;
    item.decisions.into_iter().find_map(|decision| {
        if let DecisionBound::Reading { preview, .. } = decision.bound {
            Some(preview)
        } else {
            None
        }
    })
}

pub(super) fn assert_resolved(outcome: &ApproveRequestOutcome) {
    let ApproveRequestOutcome::Done(decided) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        decided.request.details.status,
        PersonRequestStatus::Resolved
    );
}

pub(super) async fn request(
    fixture: &Fixture,
    id: &str,
) -> Result<PersonRequest, PersonRequestError> {
    let (request, _) = read_person_request_by_id(&fixture.state, &fixture.person, id).await?;
    Ok(request)
}

/// The `already_holds` of each open request the list gives.
async fn open_requests(fixture: &Fixture) -> Result<Vec<Option<String>>, PersonRequestError> {
    let filters = PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)?;
    let page = PageOptions::new(None, None, PageSizes::default()).map_err(anyhow::Error::from)?;
    let listed =
        list_person_requests(&fixture.state, &fixture.person, SPACE, page, filters).await?;
    Ok(listed
        .items
        .into_iter()
        .map(|item| item.already_holds)
        .collect())
}

pub(super) async fn lead_with_agent(
    fixture: &Fixture,
    name: &str,
) -> anyhow::Result<(Caller, Caller)> {
    let lead = person(fixture, name).await?;
    member(fixture, name, SpaceRole::Admin).await?;
    let agent = fixture.agent_named(&lead, &format!("{name} agent")).await;
    Ok((lead, agent))
}

async fn make_space(
    fixture: &Fixture,
    name: &str,
    visibility: SpaceVisibility,
) -> anyhow::Result<()> {
    let space = NewSpace::new(name.to_owned(), None)?.with_visibility(visibility);
    fixture
        .state
        .run_write(async |w| create_space(w, &fixture.person, space).await)
        .await?;
    Ok(())
}

async fn change_own_space(fixture: &Fixture, name: &str) -> anyhow::Result<()> {
    make_space(fixture, name, SpaceVisibility::Open).await?;
    let changes = SpaceChanges::new(
        Some("Crew".into()),
        Some(Some("Ships it".into())),
        None,
        None,
        None,
    )?;
    let (person, slug) = (browser(&fixture.person), name.to_lowercase());
    fixture
        .state
        .run_write(async |w| change_space(w, &person, &slug, changes).await)
        .await?;
    Ok(())
}

async fn space_changes(fixture: &Fixture, minimum: usize) -> anyhow::Result<Vec<Event>> {
    let changed = |event: &Event| event.kind == "space.changed";
    let events = wait_for_events(&fixture.database, minimum, changed).await?;
    Ok(events.into_iter().filter(changed).collect())
}

async fn join_code(fixture: &Fixture) -> anyhow::Result<String> {
    let space = read_space(&fixture.state, &fixture.person, SPACE).await?;
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, TENANT_ID, &space.id).await?;
    transaction.rollback().await?;
    Ok(code)
}

fn limited(fixture: &Fixture) -> LibraryState {
    step_up_state_with(
        fixture,
        Gates {
            entitlements: Some(Arc::new(OneMore::PrivateSpace)),
            ..Gates::default()
        },
    )
}

#[tokio::test]
async fn approve_request_is_refused_when_file_version_was_pinned_since_read() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Reviewed deletion").await;
        let file = uploaded_as(store, (&f.agent, SPACE), &task, "report.txt", b"Report").await;
        hold_for_review(&f.state, TENANT_ID, SpaceHoldScope::Tenant)
            .await
            .unwrap();
        let arguments = json!({"file": file.file_id, "version": 1, "reason": "Outdated"});
        let asked = ask(f, &f.agent, "delete_file", arguments).await.unwrap();
        let id = asked.request.details.id;
        let person = browser(&f.person);
        let preview = read_preview(&f.state, &person, &id).await;
        change_space_hold(&f.state, TENANT_ID, SpaceHoldScope::Tenant, None)
            .await
            .unwrap();
        let target = (file.key.as_str(), None);
        f.state
            .run_write(async |w| add_pin(w, &f.person, SPACE, target, None).await)
            .await
            .unwrap();

        let error = approve_as_read(&step_up_state(f), &person, (&id, preview))
            .await
            .unwrap_err();

        assert_eq!(error.code(), "request.preview_changed");
        assert!(error.to_string().contains("Pins: pin "), "{error}");
    })
    .await;
}

#[tokio::test]
async fn file_deletion_waits_for_approval_and_withdraws_when_version_is_gone() {
    with_local_blob_stores(async |store| {
        let f = &store.fixture;
        f.space().await;
        let task = f.task("Reviewed deletion").await;
        let file = uploaded_as(store, (&f.agent, SPACE), &task, "report.txt", b"Report").await;
        let other = uploaded_as(store, (&f.agent, SPACE), &task, "other.txt", b"Other").await;
        check_in_with_result(f, &task).await;
        let [first, second, third] = ask_held_deletions(
            f,
            [
                (&file.file_id, "Outdated"),
                (&file.file_id, "Old draft"),
                (&other.file_id, "Outdated"),
            ],
        )
        .await;
        let person = browser_session(&f.person);
        let state = step_up_state(f);
        create_approval_step_up(&state, &person, &second)
            .await
            .unwrap();
        let preview = read_preview(&f.state, &person, &first).await;
        let other_preview = read_preview(&f.state, &person, &third).await;
        check_in_with_result(f, &task).await;
        let at = lorebay_core::FileAt {
            space: SPACE,
            file: &file.key,
        };
        let read = lorebay_core::read_space_file_detail(&f.state, &f.person, at.clone(), None)
            .await
            .unwrap();
        assert!(matches!(read, lorebay_core::FileDetailBody::Live(_)));
        let approved = approve_as_read(&state, &person, (&first, preview)).await;
        assert_resolved(&approved.unwrap());
        let read = lorebay_core::read_space_file_detail(&f.state, &f.person, at, None)
            .await
            .unwrap();
        let lorebay_core::FileDetailBody::Erased(gone) = read else {
            panic!("approved version is live")
        };
        assert_eq!(gone.tombstone_values["reason"], "Outdated");
        assert_eq!(gone.tombstone_values["by"], "alice");
        let outcome = approve(&state, &person, &second).await.unwrap();
        assert!(matches!(outcome, ApproveRequestOutcome::Withdrawn(_)));
        let withdrawn = request(f, &second).await.unwrap();
        assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
        assert_eq!(
            withdrawn.details.cause.as_deref(),
            Some("file.version_deleted")
        );
        finish_with_deliverables(f, &task).await;
        let refused = approve_as_read(&state, &person, (&third, other_preview)).await;
        assert_eq!(refused.unwrap_err().code(), "request.preview_changed");
    })
    .await;
}

#[tokio::test]
async fn knowledge_erasure_approval_withdraws_when_scope_expands() {
    with_sqlite(async |f, _| withdraws_expanded_erasure(f).await.unwrap()).await;
    with_postgres(async |f| withdraws_expanded_erasure(f).await.unwrap()).await;
}

async fn withdraws_expanded_erasure(f: &Fixture) -> anyhow::Result<()> {
    let owner = browser_session(&f.person);
    let state = step_up_state(f);
    let (asked, target) = expanded_erasure(f, Some((&state, &owner))).await?;
    let outcome = approve(&state, &owner, &asked.request.details.id).await?;
    let ApproveRequestOutcome::Withdrawn(withdrawn) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        withdrawn.request.details.reason_code.as_deref(),
        Some("knowledge.erasure_scope_expanded")
    );
    let current =
        lorebay_core::read_knowledge_entry(&f.state, &owner, SPACE, target.clone()).await?;
    assert_eq!(current.version, Some(2));
    assert_eq!(current.content.as_deref(), Some("Second"));
    let fresh = ask(
        f,
        &f.agent,
        "erase_knowledge",
        json!({"entry":current.id,"name":"Guide","version":2}),
    )
    .await?;
    let words = serde_json::to_value(fresh.request.details.words)?;
    assert!(
        words.to_string().contains("only remaining version"),
        "{words}"
    );
    assert_resolved(&approve(&state, &owner, &fresh.request.details.id).await?);
    assert!(matches!(
        lorebay_core::read_knowledge_entry(&f.state, &owner, SPACE, target).await,
        Err(lorebay_core::KnowledgeError::NotFound)
    ));
    Ok(())
}

#[tokio::test]
async fn knowledge_erasure_approval_read_withdraws_expanded_scope() {
    with_sqlite(async |f, _| reads_expanded_erasure(f).await.unwrap()).await;
    with_postgres(async |f| reads_expanded_erasure(f).await.unwrap()).await;
}

async fn reads_expanded_erasure(f: &Fixture) -> anyhow::Result<()> {
    let (asked, _) = expanded_erasure(f, None).await?;
    let read = request(f, &asked.request.details.id).await?;
    assert_eq!(read.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        read.details.reason_code.as_deref(),
        Some("knowledge.erasure_scope_expanded")
    );
    Ok(())
}

async fn expanded_erasure(
    f: &Fixture,
    step_up: Option<(&LibraryState, &Caller)>,
) -> anyhow::Result<(AskedRequest, lorebay_core::KnowledgeTarget)> {
    f.space().await;
    let entry = create_entry(&f.state, &f.person, "Guide", "Summary", "First").await?;
    let target = lorebay_core::KnowledgeTarget::from_reference(entry.id.clone())?;
    f.state
        .run_write(async |w| {
            lorebay_core::change_knowledge_entry(
                w,
                &f.person,
                SPACE,
                lorebay_core::VersionedKnowledgeTarget::new(target.clone(), 1)?,
                lorebay_core::KnowledgeChanges::new(
                    None,
                    lorebay_core::DisplayNameChange::Keep,
                    None,
                    Some("Second".into()),
                    None,
                )?,
            )
            .await
        })
        .await?;
    let asked = ask(
        f,
        &f.agent,
        "erase_knowledge",
        json!({"entry":entry.id,"name":"Guide","version":2}),
    )
    .await?;
    if let Some((state, caller)) = step_up {
        create_approval_step_up(state, caller, &asked.request.details.id).await?;
    }
    f.state
        .run_write(async |w| {
            lorebay_core::erase_knowledge(
                w,
                &f.person,
                SPACE,
                lorebay_core::EraseKnowledgeInput {
                    target: Some(target.clone()),
                    proposal: None,
                    version: Some(1),
                    confirm: true,
                    name: Some("Guide".into()),
                },
            )
            .await
        })
        .await?;
    Ok((asked, target))
}
