use crate::helpers;
use lorebay_core::{
    AgentMembershipEffect, AgentSpace, CallOperation, preview_sponsored_agent_departure,
    resolve_agent_space,
};
use std::slice::from_ref;

use anyhow::{Context, Result};
use lorebay_core::{
    AgentAdmission, AgentAdmissionInput, AgentIdentity, CallTarget, Caller, CreatedTask,
    NewKnowledgeEntry, NewSpace, PersonDetails, PersonRequestContent, PersonRequestFilters,
    PersonRequestSource, PersonRequestStatus, PersonRequestTarget, SpaceChanges, SpaceRole,
    TargetKind, TaskEnding, TaskFinishInput, TaskResultDraft, TaskResultInput, TaskState,
    TenantKind, WriteOperation, add_person, add_space_member, admit_named_agent, agent_join_code,
    authorize_repeat, change_person, change_space, claim_task, create_knowledge_entry,
    create_space_as_owner, create_task, decide_agent_join, finish_task, list_person_requests,
    plan_task, read_agent_admissions, read_person_request, read_person_request_after_withdrawal,
    read_person_request_by_id, read_person_request_in_namespace, read_space, remove_agent,
    submit_person_request, withdraw_person_request,
};
use sea_orm::TransactionTrait;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::helpers::{
    Fixture, SPACE, change_space_member_role, org_member, page, target, title, wait_for_events,
};

async fn new_work(
    fixture: &Fixture,
    caller: &Caller,
    space: &str,
    name: &str,
) -> Result<CreatedTask> {
    Ok(fixture
        .state
        .run_write(async |write| create_task(write, caller, space, title(name)).await)
        .await?)
}

async fn planned_assignment(
    fixture: &Fixture,
    parent: &CreatedTask,
    holder: Option<&Caller>,
) -> Result<CreatedTask> {
    let planned = planned_for(fixture, &fixture.agent, parent).await?;
    if let Some(holder) = holder {
        fixture
            .state
            .run_write(async |write| claim_task(write, holder, target(&planned)).await)
            .await?;
    }
    Ok(planned)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PendingDemotion {
    owner: Caller,
    request: String,
    taskless: String,
    held: CreatedTask,
}

async fn demotion_owner(fixture: &Fixture) -> Result<Caller> {
    let state = &fixture.state;
    let bob = Caller {
        person_id: Uuid::now_v7().to_string(),
        ..fixture.person.clone()
    };
    state
        .run_write(async |write| {
            add_person(
                write,
                &bob.tenant_id,
                TenantKind::Org,
                &bob.person_id,
                PersonDetails::new("bob".into(), "Bob".into())?,
            )
            .await
        })
        .await?;
    add_space_member(state, &fixture.person, SPACE, "bob", SpaceRole::Contributor).await?;
    change_space_member_role(state, &fixture.person, SPACE, "bob", SpaceRole::Owner).await?;
    require_join_approval(fixture).await?;
    Ok(bob)
}

async fn require_join_approval(fixture: &Fixture) -> Result<()> {
    fixture
        .state
        .run_write(async |write| {
            change_space(
                write,
                &fixture.person,
                SPACE,
                SpaceChanges::new(None, None, None, Some(true), None)?,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn assert_declined_join_unchanged(fixture: &Fixture, owner: &Caller) -> Result<()> {
    let state = &fixture.state;
    let declined = fixture
        .agent_named(&fixture.person, "Declined joiner")
        .await;
    let declined_request = pending_join_id(fixture, &declined).await?;
    decide_agent_join(state, owner, &declined_request, false).await?;
    for confirm in [false, true] {
        let effects = remove_agent(state, &fixture.person, SPACE, declined.agent()?, confirm)
            .await?
            .effects;
        assert_eq!(effects.spaces, 0);
    }
    assert_eq!(
        read_agent_admissions(state, owner, declined.agent()?)
            .await?
            .remove(0)
            .state,
        "declined"
    );
    Ok(())
}

async fn pending_join_before_demotion(fixture: &Fixture, peer: &Caller) -> Result<PendingDemotion> {
    let state = &fixture.state;
    let bob = demotion_owner(fixture).await?;
    assert_declined_join_unchanged(fixture, &bob).await?;
    let held = new_work(fixture, peer, SPACE, "Long-name departure").await?;
    let pending = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Pending joiner".into(),
        }),
        ..fixture.agent.clone()
    };
    fixture.join_agent(&pending, SPACE).await;
    let admission = read_agent_admissions(state, &fixture.person, pending.agent()?)
        .await?
        .remove(0);
    assert_eq!(admission.state, "pending");
    let request = admission.request.context("pending join request")?;
    let taskless = state
        .run_write(async |write| {
            submit_person_request(
                write,
                peer,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "demotion-guide".into(),
                        None,
                        "Summary".into(),
                        "Content".into(),
                    )?,
                    rationale: Some("Publish the guide".into()),
                },
            )
            .await
        })
        .await?;
    Ok(PendingDemotion::builder()
        .owner(bob)
        .held(held)
        .request(request)
        .taskless(taskless.person_request.details.id)
        .build())
}

async fn pending_join_survives_demotion(
    fixture: &Fixture,
    demotion: &PendingDemotion,
) -> Result<()> {
    let state = &fixture.state;
    let owner = &fixture.person;
    let details = PersonDetails::new("alice".into(), format!("雪\r\n{}", "é".repeat(1997)))?;
    state
        .run_write(async |write| {
            change_person(write, &owner.tenant_id, owner.person_id(), details).await
        })
        .await?;
    change_space_member_role(state, &demotion.owner, SPACE, "alice", SpaceRole::Viewer).await?;
    let (parent, _) = read_person_request_by_id(state, &demotion.owner, &demotion.request).await?;
    assert_eq!(parent.details.status, PersonRequestStatus::Pending);
    let approved = decide_agent_join(state, &demotion.owner, &demotion.request, true).await?;
    assert_eq!(approved.state, "active");
    let (withdrawn, _) =
        read_person_request_by_id(state, &demotion.owner, &demotion.taskless).await?;
    assert_eq!(withdrawn.details.status, PersonRequestStatus::Withdrawn);
    assert_eq!(
        withdrawn.details.cause.as_deref(),
        Some("sponsor_role_changed")
    );
    let reason = withdrawn.details.reason.context("bounded Viewer reason")?;
    assert_eq!(reason.chars().count(), 2000);
    assert!(reason.starts_with("雪  é"));
    assert!(reason.ends_with("… became a Viewer of Team"));
    assert!(!reason.chars().any(char::is_control));
    let held = fixture.read(&demotion.held).await.task;
    assert_eq!(held.state, TaskState::Canceled);
    assert_eq!(held.state_reason.as_deref(), Some(reason.as_str()));
    assert_viewer_cancellation(
        fixture,
        demotion,
        held.agent_id.as_deref().context("last task agent")?,
    )
    .await?;
    state
        .run_write(async |write| {
            create_knowledge_entry(
                write,
                &demotion.owner,
                SPACE,
                NewKnowledgeEntry::new(
                    "demotion-guide".into(),
                    None,
                    "Released".into(),
                    "Body".into(),
                )?,
            )
            .await
        })
        .await?;
    Ok(())
}

async fn setup_pending_join(fixture: &Fixture, original: &Caller) -> Result<(Caller, String)> {
    let sponsor = Caller {
        person_id: Uuid::now_v7().to_string(),
        agent: None,
        agent_sign_in_id: None,
        ..original.clone()
    };
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &sponsor.tenant_id,
                TenantKind::Org,
                &sponsor.person_id,
                PersonDetails::new("canceler".into(), "Canceler".into())?,
            )
            .await
        })
        .await?;
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        "canceler",
        SpaceRole::Contributor,
    )
    .await?;
    let caller = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: "Canceled join".into(),
        }),
        ..sponsor
    };
    fixture.join_agent(&caller, SPACE).await;
    let admission = read_agent_admissions(&fixture.state, &fixture.person, caller.agent()?)
        .await?
        .remove(0);
    let id = admission.request.context("pending request")?;
    Ok((caller, id))
}

async fn withdraw_pending_join(fixture: &Fixture, original: &Caller) -> Result<()> {
    let (caller, id) = setup_pending_join(fixture, original).await?;
    assert_join_hidden(fixture, &caller, &id).await;
    assert!(
        read_person_request_after_withdrawal(&fixture.state, &caller, &id)
            .await
            .is_err()
    );
    let withdraw = async |proposal| {
        let target = PersonRequestTarget::Id(&id);
        fixture
            .state
            .run_write(async |w| withdraw_person_request(w, &caller, target, proposal).await)
            .await
    };
    assert!(
        withdraw(Some("not-a-proposal"))
            .await
            .is_err_and(|e| e.code() == "validation.failed")
    );
    let first = withdraw(None).await?;
    let repeated = withdraw(None).await?;
    assert_eq!(
        serde_json::to_value(&first)?,
        serde_json::to_value(repeated)?
    );
    let admission = read_agent_admissions(&fixture.state, &fixture.person, caller.agent()?)
        .await?
        .remove(0);
    let reread = read_person_request_after_withdrawal(&fixture.state, &caller, &id).await?;
    assert_eq!(
        (
            first.details.status,
            first
                .details
                .agent_join
                .as_ref()
                .context("join admission")?
                .state
                .as_str(),
            admission.state.as_str(),
            reread.details.status
        ),
        (
            PersonRequestStatus::Withdrawn,
            "removed",
            "removed",
            PersonRequestStatus::Withdrawn
        )
    );
    assert_join_hidden(fixture, &caller, &id).await;
    authorize_repeat(
        &fixture.state,
        &caller,
        WriteOperation::WithdrawRequest,
        CallTarget::Object(TargetKind::Request, &id),
    )
    .await?;
    Ok(())
}

async fn withdrawn_join_refuses_decision_and_removal(
    fixture: &Fixture,
    original: &Caller,
) -> Result<()> {
    let (caller, id) = setup_pending_join(fixture, original).await?;
    fixture
        .state
        .run_write(async |write| {
            withdraw_person_request(write, &caller, PersonRequestTarget::Id(&id), None).await
        })
        .await?;
    assert!(matches!(
        decide_agent_join(&fixture.state, &fixture.person, &id, true).await,
        Err(lorebay_core::AgentMembershipError::Withdrawn(_))
    ));
    helpers::remove_space_member_confirmed(&fixture.state, &fixture.person, SPACE, "canceler")
        .await?;
    assert!(
        fixture
            .state
            .run_write(async |write| withdraw_person_request(
                write,
                &caller,
                PersonRequestTarget::Id(&id),
                None
            )
            .await)
            .await
            .is_err_and(|e| matches!(e, lorebay_core::PersonRequestError::NotFound))
    );
    assert!(
        read_person_request_after_withdrawal(&fixture.state, &caller, &id)
            .await
            .is_err_and(|e| matches!(e, lorebay_core::PersonRequestError::NotFound))
    );
    assert!(
        authorize_repeat(
            &fixture.state,
            &caller,
            WriteOperation::WithdrawRequest,
            CallTarget::Object(TargetKind::Request, &id)
        )
        .await
        .is_err()
    );
    Ok(())
}

async fn assert_join_hidden(fixture: &Fixture, caller: &Caller, id: &str) {
    for read in [
        read_person_request_by_id(&fixture.state, caller, id)
            .await
            .map(|_| ()),
        read_person_request(&fixture.state, caller, SPACE, id)
            .await
            .map(|_| ()),
        read_person_request_in_namespace(&fixture.state, caller, id)
            .await
            .map(|_| ()),
    ] {
        assert!(read.is_err());
    }
}

async fn removed_join_requests_refuse_access(fixture: &Fixture) -> Result<()> {
    let state = &fixture.state;
    let caller = fixture
        .agent_named(&fixture.person, "Removed canceler")
        .await;
    let old = pending_join_id(fixture, &caller).await?;
    state
        .run_write(async |write| {
            withdraw_person_request(write, &caller, PersonRequestTarget::Id(&old), None).await
        })
        .await?;
    let other = create_space_as_owner(
        state,
        &fixture.person,
        NewSpace::new("Join refuge".into(), None)?,
    )
    .await?;
    fixture.join_agent(&caller, &other.slug).await;
    fixture.join_agent(&caller, SPACE).await;
    let pending = pending_join_id(fixture, &caller).await?;
    remove_agent(state, &fixture.person, SPACE, caller.agent()?, true).await?;
    let (removed, _) = read_person_request_by_id(state, &fixture.person, &pending).await?;
    assert_eq!(removed.details.cause.as_deref(), Some("agent_removed"));
    for id in [&old, &pending] {
        assert!(matches!(
            read_person_request_after_withdrawal(state, &caller, id).await,
            Err(lorebay_core::PersonRequestError::NotFound)
        ));
        assert!(matches!(
            state
                .run_write(async |write| {
                    withdraw_person_request(write, &caller, PersonRequestTarget::Id(id), None).await
                })
                .await,
            Err(lorebay_core::PersonRequestError::NotFound)
        ));
        assert!(matches!(
            authorize_repeat(
                state,
                &caller,
                WriteOperation::WithdrawRequest,
                CallTarget::Object(TargetKind::Request, id)
            )
            .await,
            Err(lorebay_core::SpaceError::Access(
                lorebay_core::SpaceAccessError::NotFound
            ))
        ));
    }
    Ok(())
}

async fn pending_join_id(fixture: &Fixture, caller: &Caller) -> Result<String> {
    read_agent_admissions(&fixture.state, &fixture.person, caller.agent()?)
        .await?
        .into_iter()
        .find(|row| row.state == "pending")
        .context("pending admission")?
        .request
        .context("pending request")
}

async fn assert_viewer_cancellation(
    fixture: &Fixture,
    demotion: &PendingDemotion,
    agent: &str,
) -> Result<()> {
    let is_cancellation = |event: &lorebay_core::Event| {
        event.kind == "task.canceled"
            && event
                .refs
                .record
                .as_ref()
                .and_then(|record| record.key.as_ref())
                == Some(&demotion.held.key)
    };
    let events = wait_for_events(&fixture.database, 1, is_cancellation).await?;
    let event = events
        .iter()
        .find(|event| is_cancellation(event))
        .context("Viewer task cancellation")?;
    assert_eq!(event.operation, "ChangeMember");
    assert_eq!(
        event.recipients,
        vec![Uuid::parse_str(fixture.person.person_id())?]
    );
    assert_eq!(event.metadata["agent"], agent);
    assert_eq!(
        event
            .actor
            .as_ref()
            .context("Viewer actor")?
            .person_id
            .to_string(),
        demotion.owner.person_id
    );
    assert_eq!(event.metadata["cause"], "sponsor_role_changed");
    Ok(())
}

pub(super) async fn returned_assignment(fixture: &Fixture) -> Result<CreatedTask> {
    let parent = fixture.task("Surviving parent").await;
    let planned = planned_assignment(fixture, &parent, Some(&fixture.agent)).await?;
    fixture
        .state
        .run_write(async |write| {
            finish_task(
                write,
                &fixture.agent,
                target(&parent),
                TaskFinishInput {
                    spend: None,
                    title: None,
                    result: Some(TaskResultInput::try_new(
                        TaskResultDraft::builder()
                            .headline(Some("Done".to_owned()))
                            .build(),
                    )?),
                    review: None,
                    reviewer: None,
                    ending: TaskEnding::Done,
                },
            )
            .await
        })
        .await?;
    Ok(planned)
}

async fn planned_for(
    fixture: &Fixture,
    planner: &Caller,
    parent: &CreatedTask,
) -> Result<CreatedTask> {
    Ok(fixture
        .state
        .run_write(async |write| {
            plan_task(
                write,
                planner,
                SPACE,
                parent.task_id.expose(),
                title("Planned assignment"),
            )
            .await
        })
        .await?)
}

#[tokio::test]
async fn archived_space_checks_agent_targets_without_exposing_hidden_ids() {
    super::with_postgres(async |fixture| archived_agent_targets(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| archived_agent_targets(fixture).await.unwrap()).await;
}

async fn archived_agent_targets(fixture: &Fixture) -> Result<()> {
    use crate::helpers::{org_member, rm_person};
    use lorebay_core::read_space;

    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let refuge = create_space_as_owner(state, owner, NewSpace::new("Refuge".into(), None)?).await?;
    let (sponsor, _) = org_member(
        state,
        &Default::default(),
        owner,
        "partner",
        &[SPACE, &refuge.id],
    )
    .await;
    let agent = fixture.agent_named(&sponsor, "Partner tool").await;
    fixture.join_agent(&agent, &refuge.id).await;
    let opened = state
        .run_write(async |write| {
            submit_person_request(
                write,
                &sponsor,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "draft.md".into(),
                        None,
                        "A draft".into(),
                        "Draft text".into(),
                    )?,
                    rationale: None,
                },
            )
            .await
        })
        .await?;
    let hidden = opened.person_request.details.proposals[0].target.id.clone();
    helpers::archive_space_confirmed(state, owner, SPACE).await?;
    let archived = read_space(state, &agent, SPACE)
        .await
        .err()
        .context("expected an archive refusal")?;
    assert_eq!(archived.code(), "space.archived");
    assert_eq!(
        archived.to_string(),
        "The space is archived. Ask an Owner to restore it in the space's Settings."
    );
    check_hidden_knowledge_target(state, &agent, &hidden).await?;
    rm_person(state, &sponsor.tenant_id, sponsor.person_id()).await?;
    let space = read_space(state, &agent, SPACE)
        .await
        .err()
        .context("expected refusal")?;
    assert_eq!(space.code(), "not_found.generic");
    assert!(!space.to_string().contains("Team"));
    Ok(())
}

async fn check_hidden_knowledge_target(
    state: &lorebay_core::LibraryState,
    agent: &Caller,
    hidden: &str,
) -> Result<()> {
    use lorebay_core::read_knowledge_entry_by_id;
    let unknown = Uuid::now_v7().to_string();
    let expected = read_knowledge_entry_by_id(state, agent, &unknown)
        .await
        .err()
        .context("expected refusal")?;
    let hidden = read_knowledge_entry_by_id(state, agent, hidden)
        .await
        .err()
        .context("expected refusal")?;
    assert_eq!(hidden.code(), expected.code());
    assert_eq!(hidden.to_string(), expected.to_string());
    Ok(())
}

#[tokio::test]
async fn removed_agent_returns_as_viewer_after_lead_approval() {
    super::with_postgres(async |fixture| approve_viewer_return(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| approve_viewer_return(fixture).await.unwrap()).await;
}

async fn approve_viewer_return(fixture: &Fixture) -> Result<()> {
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let space = create_space_as_owner(
        state,
        owner,
        NewSpace::new("Review".into(), None)?.agent_joining(false, SpaceRole::Contributor)?,
    )
    .await?;
    fixture.join_agent(agent, &space.id).await;
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    transaction.commit().await?;
    remove_agent(state, owner, &space.id, agent.agent()?, true).await?;
    assert!(read_space(state, agent, &space.id).await.is_err());
    let defaults = SpaceChanges::new(None, None, None, None, Some(SpaceRole::Viewer))?;
    state
        .run_write(async |write| change_space(write, owner, &space.id, defaults).await)
        .await?;

    let first = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(first.state, "pending");
    assert_eq!(first.waiting_on.as_slice(), from_ref(&owner.person_id));
    let first_request = first.request.context("return request")?;
    let repeated = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(repeated.request.as_deref(), Some(first_request.as_str()));
    let pending = PersonRequestFilters::new(Some(PersonRequestStatus::Pending), None)?;
    let requests = list_person_requests(state, owner, &space.id, page(), pending).await?;
    assert_eq!(requests.items.len(), 1);
    assert!(read_space(state, agent, &space.id).await.is_err());
    decide_agent_join(state, owner, &first_request, false).await?;
    assert!(read_space(state, agent, &space.id).await.is_err());

    let retry = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(retry.state, "pending");
    let retry_request = retry.request.context("retry request")?;
    assert_ne!(retry_request, first_request);
    remove_agent(state, owner, &space.id, agent.agent()?, true).await?;
    let defaults = SpaceChanges::new(None, None, None, None, Some(SpaceRole::Contributor))?;
    state
        .run_write(async |write| change_space(write, owner, &space.id, defaults).await)
        .await?;
    let returning = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(returning.state, "pending");
    let return_request = returning.request.context("request after second removal")?;
    decide_agent_join(state, owner, &return_request, true).await?;
    let returned = read_space(state, agent, &space.id).await?;
    assert_eq!(returned.role, SpaceRole::Viewer);
    Ok(())
}

async fn return_with_code(fixture: &Fixture, space: &str, code: &str) -> Result<AgentAdmission> {
    let caller = &fixture.agent;
    let input = AgentAdmissionInput::builder()
        .agent(caller.agent.clone().context("named agent")?)
        .code(code)
        .now(lorebay_types::now_millis()?)
        .build();
    fixture
        .state
        .run_write(async |write| {
            write
                .begin_agent_join(caller, space, &input.agent.name, false)
                .await?;
            Ok(admit_named_agent(write, caller, input).await?)
        })
        .await
}

async fn run_pending_demotion(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let peer = fixture.agent_named(&fixture.person, "Other agent").await;
    let demotion = pending_join_before_demotion(fixture, &peer).await?;
    pending_join_survives_demotion(fixture, &demotion).await
}

async fn run_withdraw_pending_join(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    require_join_approval(fixture).await?;
    withdraw_pending_join(fixture, &fixture.agent).await
}

async fn run_withdrawn_join_refusals(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    require_join_approval(fixture).await?;
    withdrawn_join_refuses_decision_and_removal(fixture, &fixture.agent).await
}

async fn run_removed_join_requests_refuse_access(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    require_join_approval(fixture).await?;
    removed_join_requests_refuse_access(fixture).await
}

#[tokio::test]
async fn sponsor_removal_omits_name_from_earlier_departure() {
    super::with_postgres(async |fixture| assert_latest_departure(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_latest_departure(fixture).await.unwrap()).await;
}

async fn assert_latest_departure(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let (sponsor, _) = org_member(state, &Default::default(), owner, "partner", &[SPACE]).await;
    let agent = fixture.agent_named(&sponsor, "Partner tool").await;
    let space = read_space(state, owner, SPACE).await?;
    helpers::leave_space_confirmed(state, &sponsor, &space.id, &Default::default()).await?;
    add_space_member(state, owner, &space.id, "partner", SpaceRole::Contributor).await?;
    let changes = SpaceChanges::new(Some("New name".into()), None, None, None, None)?;
    state
        .run_write(async |write| change_space(write, owner, &space.id, changes).await)
        .await?;
    helpers::remove_space_member_confirmed(state, owner, &space.id, "partner").await?;

    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    let refusal = lorebay_core::space_for_join(&transaction, &agent, &code, "Partner tool")
        .await
        .err()
        .context("expected a sponsor removal refusal")?;
    assert!(
        refusal
            .to_string()
            .starts_with("partner was removed from the space.")
    );
    transaction.commit().await?;
    Ok(())
}

#[tokio::test]
async fn withdraw_pending_agent_join_hides_request_and_removes_admission() {
    super::with_postgres(async |fixture| run_withdraw_pending_join(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| run_withdraw_pending_join(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn withdrawn_agent_join_refuses_decision_and_removal_hides_request() {
    super::with_postgres(async |fixture| run_withdrawn_join_refusals(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| run_withdrawn_join_refusals(fixture).await.unwrap())
        .await;
}

#[tokio::test]
async fn sponsor_demotion_settles_work_and_keeps_pending_join() {
    super::with_postgres(async |fixture| run_pending_demotion(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| run_pending_demotion(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn removed_agent_join_requests_refuse_access() {
    super::with_postgres(async |fixture| {
        run_removed_join_requests_refuse_access(fixture)
            .await
            .unwrap();
    })
    .await;
    super::with_sqlite(async |fixture, _| {
        run_removed_join_requests_refuse_access(fixture)
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn removing_pending_return_keeps_renamed_space_unnamed() {
    super::with_postgres(async |fixture| assert_removed_return(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_removed_return(fixture).await.unwrap()).await;
}

async fn assert_removed_return(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let space = read_space(state, owner, SPACE).await?;
    let space = rename_after_removing_agent(fixture, &space.id, "Renamed team").await?;
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    transaction.commit().await?;
    let returning = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(returning.state, "pending");

    remove_agent(state, owner, &space.id, agent.agent()?, true).await?;
    let notice = lorebay_core::read_departure_notice(state, agent)
        .await?
        .context("expected a departure notice")?;
    assert_eq!(notice.code, "agent.disconnected");
    assert!(!notice.sentence.contains(&space.name));
    Ok(())
}

#[tokio::test]
async fn pending_return_omits_renamed_space_for_agent() {
    super::with_postgres(async |fixture| assert_pending_return(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_pending_return(fixture).await.unwrap()).await;
}

async fn assert_pending_return(fixture: &Fixture) -> Result<()> {
    let (space, other) = removed_agent_with_other_space(fixture).await?;
    let (state, agent) = (&fixture.state, &fixture.agent);
    let transaction = fixture.database.begin().await?;
    let code = agent_join_code(&transaction, &agent.tenant_id, &space.id).await?;
    transaction.commit().await?;

    let returning = return_with_code(fixture, &space.id, &code).await?;
    assert_eq!(returning.state, "pending");
    let AgentSpace::Ambiguous(choices) =
        resolve_agent_space(state, agent, CallOperation::Read("list_tasks"), None).await?
    else {
        anyhow::bail!("expected a space choice");
    };
    let [unnamed, active] = choices.as_slice() else {
        anyhow::bail!("expected two space choices");
    };
    assert_eq!(unnamed.id, space.id);
    assert!(unnamed.waiting && unnamed.name.is_empty());
    assert_eq!((&active.id, &active.name), (&other.id, &other.name));
    Ok(())
}

async fn removed_agent_with_other_space(
    fixture: &Fixture,
) -> Result<(lorebay_core::Space, lorebay_core::Space)> {
    fixture.space().await;
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    let other = create_space_as_owner(state, owner, NewSpace::new("Other".into(), None)?).await?;
    fixture.join_agent(agent, &other.id).await;
    let space = read_space(state, owner, SPACE).await?;
    let renamed = rename_after_removing_agent(fixture, &space.id, "Renamed after removal").await?;
    Ok((renamed, other))
}

async fn rename_after_removing_agent(
    fixture: &Fixture,
    space: &str,
    name: &str,
) -> Result<lorebay_core::Space> {
    let (state, owner, agent) = (&fixture.state, &fixture.person, &fixture.agent);
    remove_agent(state, owner, space, agent.agent()?, true).await?;
    let changes = SpaceChanges::new(Some(name.into()), None, None, None, None)?;
    Ok(state
        .run_write(async |write| change_space(write, owner, space, changes).await)
        .await?)
}

#[tokio::test]
async fn preview_sponsored_agent_departure_finds_sponsors_work() {
    super::with_postgres(async |fixture| assert_sponsored_preview(fixture).await.unwrap()).await;
    super::with_sqlite(async |fixture, _| assert_sponsored_preview(fixture).await.unwrap()).await;
}

async fn assert_sponsored_preview(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    fixture.task("Working for the sponsor").await;
    let tx = fixture.database.begin().await?;

    let preview = preview_sponsored_agent_departure(
        &tx,
        &fixture.person.tenant_id,
        fixture.person.person_id(),
        (None, AgentMembershipEffect::Remove),
        &fixture.state.settings().catalogs,
    )
    .await?;

    assert_eq!(preview.working_tasks, 1);
    tx.rollback().await?;
    Ok(())
}
