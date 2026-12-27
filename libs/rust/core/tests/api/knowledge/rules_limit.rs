use anyhow::{Result, bail};
use lorebay_core::{
    ApprovePersonRequestOutcome, Caller, CreateStepUpInput, DisplayNameChange, KnowledgeChanges,
    KnowledgeTarget, LibraryState, PersonRequestContent, PersonRequestSource, StepUpTarget,
    SubmittedPersonRequest, VersionedKnowledgeTarget, approve_person_request, create_step_up,
    read_knowledge_entry, roll_back_knowledge_entry, submit_person_request,
};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use uuid::Uuid;

use super::{change, create, mark_rule};
use crate::helpers::{Fixture, Gates, Pause, SPACE, browser, next_pid, with_postgres};

#[derive(Clone, Copy)]
enum Growth {
    Approve,
    Change,
    Rollback,
}

#[tokio::test]
async fn change_rule_respects_limit_after_concurrent_approval() {
    with_postgres(async |f| concurrent_growth(f, Growth::Change).await.unwrap()).await;
}

#[tokio::test]
async fn rollback_rule_respects_limit_after_concurrent_approval() {
    with_postgres(async |f| concurrent_growth(f, Growth::Rollback).await.unwrap()).await;
}

#[tokio::test]
async fn approve_rule_respects_limit_after_concurrent_approval() {
    with_postgres(async |f| concurrent_growth(f, Growth::Approve).await.unwrap()).await;
}

async fn concurrent_growth(f: &Fixture, growth: Growth) -> Result<()> {
    f.space().await;
    create(&f.state, &f.person, "First", "Rule", &"x".repeat(6000)).await?;
    create(&f.state, &f.person, "Second", "Rule", &"x".repeat(4000)).await?;
    mark_rule(&f.state, &f.person, "K-1").await?;
    mark_rule(&f.state, &f.person, "K-2").await?;
    change(&f.state, &f.person, Some(&"x".repeat(4000)), None, 2).await?;
    let first = proposal(f, "K-2", 2).await?;
    let second = match growth {
        Growth::Approve => Some(proposal(f, "K-1", 3).await?),
        Growth::Change | Growth::Rollback => None,
    };
    let mut person = browser(&f.person);
    person.person_sign_in_id = Some(Uuid::now_v7().to_string());
    for proposed in [&first].into_iter().chain(second.iter()) {
        confirm(f, &person, proposed).await?;
    }
    let held = Pause::default();
    let state = rules_state(
        f,
        Gates {
            before_commit: Some(held.gate()),
            ..Gates::default()
        },
    );
    let approver = person.clone();
    let mut writing = tokio::spawn(async move { approve(&state, &approver, first).await });
    tokio::select! {
        result = &mut writing => { result??; bail!("Approval finished before its commit gate"); }
        () = held.reached() => {}
    }
    let (report_pid, mut pid) = mpsc::unbounded_channel();
    let state = rules_state(
        f,
        Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        },
    );
    let competing = tokio::spawn(async move {
        match growth {
            Growth::Approve => approve(&state, &person, second.unwrap())
                .await
                .map_err(|error| error.code().to_owned()),
            Growth::Change => change(&state, &person, Some(&"x".repeat(6000)), None, 3)
                .await
                .map(|_| ())
                .map_err(|error| error.code().to_owned()),
            Growth::Rollback => state
                .run_write(async |write| {
                    roll_back_knowledge_entry(write, &person, SPACE, target("K-1", 3)?, 1).await
                })
                .await
                .map(|_| ())
                .map_err(|error| error.code().to_owned()),
        }
    });
    assert_race(f, &held, writing, competing, next_pid(&mut pid).await).await?;
    assert_rule_bodies(f).await
}

async fn assert_race(
    f: &Fixture,
    held: &Pause,
    writing: JoinHandle<Result<(), lorebay_core::PersonRequestError>>,
    mut competing: JoinHandle<Result<(), String>>,
    pid: i32,
) -> Result<()> {
    let early = tokio::select! {
        result = &mut competing => Some(result?),
        () = f.wait_for_lock(pid) => None,
    };
    held.release();
    writing.await??;
    let failure = match early {
        Some(result) => result,
        None => competing.await?,
    }
    .unwrap_err();
    assert_eq!(failure, "knowledge.rules_limit_reached");
    Ok(())
}

async fn assert_rule_bodies(f: &Fixture) -> Result<()> {
    let mut total = 0;
    for (key, length) in [("K-1", 4000), ("K-2", 6000)] {
        let entry = read_knowledge_entry(
            &f.state,
            &f.person,
            SPACE,
            KnowledgeTarget::from_reference(key.to_owned())?,
        )
        .await?;
        let body = entry.content.unwrap();
        assert_eq!(body.chars().count(), length);
        total += body.chars().count();
    }
    assert_eq!(total, 10_000);
    Ok(())
}

fn rules_state(f: &Fixture, mut gates: Gates) -> LibraryState {
    gates.decision_pages.step_up = true;
    f.state_with(gates)
}

async fn confirm(f: &Fixture, caller: &Caller, proposed: &SubmittedPersonRequest) -> Result<()> {
    let state = rules_state(f, Gates::default());
    let hash = &proposed.person_request.details.proposals[0].hash;
    let request_id = proposed.person_request.details.id.parse::<Uuid>()?;
    let proposal_id = proposed.proposal_ids[0].parse::<Uuid>()?;
    state
        .run_write(async |write| {
            create_step_up(
                write,
                caller,
                CreateStepUpInput::builder()
                    .request_id(Some(request_id))
                    .goal_id(None)
                    .target(StepUpTarget::Proposal {
                        proposal: proposal_id,
                        hash: hash.as_str(),
                    })
                    .build(),
            )
            .await
        })
        .await?;
    Ok(())
}

fn target(key: &str, version: i64) -> Result<VersionedKnowledgeTarget> {
    Ok(VersionedKnowledgeTarget::new(
        KnowledgeTarget::from_reference(key.to_owned())?,
        version,
    )?)
}

async fn proposal(f: &Fixture, key: &str, version: i64) -> Result<SubmittedPersonRequest> {
    let changes = KnowledgeChanges::new(
        None,
        DisplayNameChange::Keep,
        None,
        Some("x".repeat(6000)),
        None,
    )?;
    Ok(f.state
        .run_write(async |write| {
            submit_person_request(
                write,
                &f.agent,
                PersonRequestSource::Space(SPACE),
                PersonRequestContent::Change {
                    target: target(key, version)?,
                    changes,
                    rationale: Some("Expand rule.".to_owned()),
                },
            )
            .await
        })
        .await?)
}

async fn approve(
    state: &LibraryState,
    caller: &Caller,
    proposed: SubmittedPersonRequest,
) -> Result<(), lorebay_core::PersonRequestError> {
    let hash = proposed.person_request.details.proposals[0].hash.clone();
    let outcome = state
        .run_write(async |write| {
            approve_person_request(
                write,
                caller,
                SPACE,
                &proposed.proposal_ids[0],
                (hash, None),
            )
            .await
        })
        .await?;
    assert!(matches!(outcome, ApprovePersonRequestOutcome::Done { .. }));
    Ok(())
}
