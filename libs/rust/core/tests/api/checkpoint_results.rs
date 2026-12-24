use lorebay_core::{
    CheckpointAdded, CheckpointLack, CheckpointResultAdded, ConfidenceLevel, CreatedTask,
    DecisionInput, HistoryPageInput, LinkAddress, NewAgentFileLink, NewCheckpoint, OpenNoteInput,
    ResultConfidence, ResultDeliverable, ResultSection, TaskChanges, TaskInclude, TaskResultDraft,
    TaskResultInput, VerifiedAgentOutcome, VerifiedItemInput, add_checkpoint, change_task,
    link_agent_file, read_task, read_task_history, read_task_results,
};

use super::helpers::{Fixture, SPACE, page, target, with_postgres, with_sqlite};

#[tokio::test]
async fn checkpoints_keep_result_snapshots_and_report_lacks() {
    with_sqlite(async |fixture, _| verify_checkpoint_snapshots(fixture).await).await;
    with_postgres(verify_checkpoint_snapshots).await;
}

async fn verify_checkpoint_snapshots(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Checkpoint snapshots").await;
    link(fixture, &task, "https://example.com/one").await;
    let first = checkpoint_with(fixture, &task, "First step", result_a()).await;
    assert_eq!(first.lacks, expected_lacks_a());
    let first_snap = first.checkpoint.result.as_ref().unwrap();
    assert_eq!(first_snap.notes_since, 0);
    assert_eq!(first_snap.added.verified, vec!["V-1"]);
    assert_eq!(
        deliverable_links(&first_snap.result.deliverables),
        vec!["https://example.com/one"]
    );

    change_result(fixture, &task, between_a_and_b()).await;
    link(fixture, &task, "https://example.com/two").await;
    let second = checkpoint_with(fixture, &task, "Second step", result_b()).await;
    assert_eq!(
        second.lacks,
        vec![lack(ResultSection::Verified, "evidence for V-1")]
    );
    let second_snap = second.checkpoint.result.as_ref().unwrap();
    assert_eq!(
        second_snap.added,
        CheckpointResultAdded {
            decisions: vec![2],
            verified: vec!["V-2".to_owned()],
            open: vec![1],
        }
    );
    assert_eq!(
        deliverable_links(&second_snap.result.deliverables),
        vec!["https://example.com/one", "https://example.com/two"]
    );

    change_result(fixture, &task, result_c()).await;
    let history = read_task_history(
        &fixture.state,
        &fixture.person,
        target(&task),
        HistoryPageInput::builder().build(),
    )
    .await
    .unwrap();
    assert_history_snapshots(&history.items, &first, &second);
    assert_draft_and_outline(fixture, &task).await;
}

fn assert_history_snapshots(
    items: &[lorebay_core::Checkpoint],
    first: &CheckpointAdded,
    second: &CheckpointAdded,
) {
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].at, first.checkpoint.at);
    assert_eq!(items[1].at, second.checkpoint.at);
    assert!(items[0].at < items[1].at);
    let snap_a = items[0].result.as_ref().unwrap();
    let snap_b = items[1].result.as_ref().unwrap();
    assert_eq!(snap_a.result.headline.as_deref(), Some("Result A"));
    assert_eq!(
        deliverable_links(&snap_a.result.deliverables),
        vec!["https://example.com/one"]
    );
    assert_eq!(
        snap_a.added,
        first.checkpoint.result.as_ref().unwrap().added
    );
    assert_eq!(snap_a.notes_since, 1);
    assert_eq!(snap_b.result.headline.as_deref(), Some("Result B"));
    assert_eq!(
        deliverable_links(&snap_b.result.deliverables),
        vec!["https://example.com/one", "https://example.com/two"]
    );
    assert_eq!(
        snap_b.added,
        second.checkpoint.result.as_ref().unwrap().added
    );
    assert_eq!(snap_b.notes_since, 0);
}

async fn assert_draft_and_outline(fixture: &Fixture, task: &CreatedTask) {
    let read = read_task(
        &fixture.state,
        &fixture.person,
        SPACE,
        &task.key,
        Some(TaskInclude::Outline(page())),
    )
    .await
    .unwrap();
    assert_eq!(read.task.result_version, 0);
    assert_eq!(
        read.task.result.as_ref().unwrap().headline.as_deref(),
        Some("Result C")
    );
    assert!(
        read.outline
            .unwrap()
            .items
            .iter()
            .all(|cp| cp.result.is_none())
    );
    let versions = read_task_results(&fixture.state, &fixture.person, SPACE, &task.key, page())
        .await
        .unwrap();
    assert!(versions.items.is_empty());
}

async fn link(fixture: &Fixture, task: &CreatedTask, address: &str) {
    let link = NewAgentFileLink::builder()
        .address(LinkAddress::try_from(address.to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| {
            link_agent_file(write, &fixture.agent, target(task), link).await?;
            Ok::<_, lorebay_core::AgentFileError>(())
        })
        .await
        .unwrap();
}

async fn checkpoint_with(
    fixture: &Fixture,
    task: &CreatedTask,
    headline: &str,
    result: TaskResultInput,
) -> CheckpointAdded {
    let input = NewCheckpoint {
        headline: headline.to_owned().try_into().unwrap(),
        body: None,
        steps: None,
        result: Some(result),
    };
    fixture
        .state
        .run_write(async |write| add_checkpoint(write, &fixture.agent, target(task), input).await)
        .await
        .unwrap()
}

async fn change_result(fixture: &Fixture, task: &CreatedTask, result: TaskResultInput) {
    let changes = TaskChanges::builder().result(Some(result)).build();
    fixture
        .state
        .run_write(async |write| change_task(write, &fixture.agent, target(task), changes).await)
        .await
        .unwrap();
}

fn result_a() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Result A".to_owned()))
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Check A")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
            ])
            .build(),
    )
    .unwrap()
}

fn between_a_and_b() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Between".to_owned()))
            .decisions(vec![
                DecisionInput::builder().choice("Mid decision").build(),
            ])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Check A")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
            ])
            .build(),
    )
    .unwrap()
}

fn result_b() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Result B".to_owned()))
            .decisions(vec![
                DecisionInput::builder().choice("Mid decision").build(),
                DecisionInput::builder().choice("Decision B").build(),
            ])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Check A")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
                VerifiedItemInput::builder()
                    .what("Check B")
                    .outcome(VerifiedAgentOutcome::NotRun)
                    .build(),
            ])
            .open(vec![OpenNoteInput::builder().text("Open B").build()])
            .next(Some("Next B".to_owned()))
            .confidence(Some(
                ResultConfidence::builder()
                    .level(ConfidenceLevel::High)
                    .reason("Ready")
                    .build(),
            ))
            .build(),
    )
    .unwrap()
}

fn result_c() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Result C".to_owned()))
            .build(),
    )
    .unwrap()
}

fn lack(section: ResultSection, name: &str) -> CheckpointLack {
    CheckpointLack {
        section,
        name: name.to_owned(),
    }
}

fn expected_lacks_a() -> Vec<CheckpointLack> {
    vec![
        lack(ResultSection::Decisions, "Decisions"),
        lack(ResultSection::Open, "Open"),
        lack(ResultSection::Next, "Next"),
        lack(ResultSection::Confidence, "Confidence"),
        lack(ResultSection::Verified, "evidence for V-1"),
    ]
}

fn deliverable_links(deliverables: &[ResultDeliverable]) -> Vec<&str> {
    deliverables
        .iter()
        .filter_map(|item| match item {
            ResultDeliverable::File(summary) => {
                summary.file.link.as_ref().map(|link| link.address.as_str())
            }
            ResultDeliverable::Tombstone(_) => None,
        })
        .collect()
}
