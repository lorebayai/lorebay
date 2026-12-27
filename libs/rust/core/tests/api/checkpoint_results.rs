use lorebay_core::{
    AgentFileName, AgentFileStore, AgentFileSummary, AskQuestion, Caller, CheckpointAdded,
    CheckpointLack, CheckpointResult, CheckpointResultAdded, ConfidenceLevel, CreatedTask,
    DecisionInput, HistoryPageInput, LinkAddress, NewAgentFile, NewAgentFileLink,
    NewAgentFileStore, NewCheckpoint, NotePassageInput, OpenNoteInput, OpenNoteKind, PersonDetails,
    PersonRequestStatus, ResultConfidence, ResultDeliverable, ResultSection, SpaceRole,
    TaskChanges, TaskInclude, TaskResultDraft, TaskResultInput, TaskState, TenantKind,
    VerifiedAgentOutcome, VerifiedItemInput, add_checkpoint, add_person, add_space_member,
    ask_question, change_task, link_agent_file, read_checkpoint, read_person_request, read_task,
    read_task_history, read_task_results, start_agent_file_store,
};
use serde_json::json;

use super::helpers::{self, Fixture, SPACE, page, target, with_postgres, with_sqlite};

#[tokio::test]
async fn checkpoints_keep_result_snapshots_and_report_lacks() {
    with_sqlite(async |fixture, _| verify_checkpoint_snapshots(fixture).await).await;
    with_postgres(verify_checkpoint_snapshots).await;
}

#[tokio::test]
async fn complete_checkpoint_result_reports_empty_lacks() {
    with_sqlite(async |fixture, _| verify_complete_lacks(fixture).await).await;
    with_postgres(verify_complete_lacks).await;
}

#[tokio::test]
async fn checkpoint_with_result_stales_open_request() {
    with_sqlite(async |fixture, _| verify_checkpoint_stales_open_request(fixture).await).await;
    with_postgres(verify_checkpoint_stales_open_request).await;
}

#[tokio::test]
async fn deleted_file_tombstones_snapshot_deliverable_and_drops_passage() {
    with_sqlite(async |fixture, _| verify_deleted_file_in_snapshot(fixture).await).await;
    with_postgres(verify_deleted_file_in_snapshot).await;
}

#[tokio::test]
async fn other_persons_agent_qualifies_checkpoint_snapshot_names() {
    with_sqlite(async |fixture, _| verify_qualified_snapshot_names(fixture).await).await;
    with_postgres(verify_qualified_snapshot_names).await;
}

async fn verify_qualified_snapshot_names(fixture: &Fixture) {
    fixture.space().await;
    let bob_agent = other_persons_agent(fixture, "bob", "Scout").await;
    let task = fixture.task("Qualified snapshot").await;
    link(fixture, &task, "https://example.com/one").await;
    let added = checkpoint_with(fixture, &task, "Step 1", result_a()).await;
    let history = read_task_history(
        &fixture.state,
        &bob_agent,
        target(&task),
        HistoryPageInput::builder().build(),
    )
    .await
    .unwrap();
    let replayed = read_checkpoint(
        &fixture.state,
        &bob_agent,
        task.task_id.expose(),
        &added.checkpoint.id,
    )
    .await
    .unwrap();
    assert_eq!(history.items[0].agent.name, "alice's research");
    assert_eq!(replayed.checkpoint.agent.name, "alice's research");
    for snap in [
        history.items[0].result.as_ref().unwrap(),
        replayed.checkpoint.result.as_ref().unwrap(),
    ] {
        assert!(matches!(
            &snap.result.deliverables[0],
            ResultDeliverable::File(file) if file.file.agent_name.as_deref() == Some("alice's research")
        ));
    }
    assert_eq!(added.checkpoint.agent.name, "research");
}

async fn other_persons_agent(fixture: &Fixture, username: &str, agent_name: &str) -> Caller {
    let person_id = uuid::Uuid::now_v7().to_string();
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &person_id,
                PersonDetails::new(username.to_owned(), username.to_owned()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    add_space_member(
        &fixture.state,
        &fixture.person,
        SPACE,
        username,
        SpaceRole::Contributor,
    )
    .await
    .unwrap();
    let person = Caller {
        person_id,
        account_id: Some(uuid::Uuid::now_v7().to_string()),
        agent: None,
        ..fixture.person.clone()
    };
    fixture.agent_named(&person, agent_name).await
}

async fn verify_complete_lacks(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Complete checkpoint").await;
    link(fixture, &task, "https://example.com/complete").await;
    let added = checkpoint_with(fixture, &task, "All done", complete_result()).await;
    assert!(added.lacks.is_empty());
}

async fn verify_checkpoint_stales_open_request(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Stale request").await;
    checkpoint_with(fixture, &task, "First draft", result_c()).await;
    let question: AskQuestion = serde_json::from_value(json!({
        "to": fixture.person.person_id,
        "task_id": task.task_id,
        "wait": true,
        "question": "Which route?",
        "options": [{"label": "East"}]
    }))
    .unwrap();
    let asked = fixture
        .state
        .run_write(async |write| ask_question(write, &fixture.agent, SPACE, question).await)
        .await
        .unwrap();
    assert_eq!(fixture.read(&task).await.task.state, TaskState::Waiting);

    checkpoint_with(fixture, &task, "Result update", result_c()).await;
    let request = read_person_request(
        &fixture.state,
        &fixture.person,
        SPACE,
        &asked.request.details.id,
    )
    .await
    .unwrap();
    assert_eq!(request.details.status, PersonRequestStatus::Stale);
    assert_eq!(fixture.read(&task).await.task.state, TaskState::Working);
}

async fn verify_deleted_file_in_snapshot(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Deleted snapshot file").await;
    let file = upload_markdown(fixture, &task).await;
    let first = checkpoint_with(fixture, &task, "With passage", passage_result(&file.key)).await;
    assert!(
        first.checkpoint.result.as_ref().unwrap().result.open[0]
            .passage
            .is_some()
    );
    helpers::delete(&fixture.state, &fixture.person, target(&task), &file.key)
        .await
        .unwrap();
    let history = read_task_history(
        &fixture.state,
        &fixture.person,
        target(&task),
        HistoryPageInput::builder().build(),
    )
    .await
    .unwrap();
    let snap = &history.items[0].result.as_ref().unwrap().result;
    let tombstones: Vec<_> = snap
        .deliverables
        .iter()
        .filter_map(|item| match item {
            ResultDeliverable::Tombstone(tombstone) => Some(tombstone),
            ResultDeliverable::File(_) => None,
        })
        .collect();
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].name, "notes.md");
    assert!(tombstones[0].tombstone.starts_with("v1 deleted by "));
    assert_eq!(snap.open[0].text, "Check line 2");
    assert_eq!(snap.open[0].passage, None);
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
    assert_snapshot_a(snap_a, first);
    assert_snapshot_b(snap_b, &first.checkpoint.id, second);
}

fn assert_snapshot_a(snap_a: &CheckpointResult, first: &CheckpointAdded) {
    assert_eq!(snap_a.result.headline.as_deref(), Some("Result A"));
    assert_eq!(
        deliverable_links(&snap_a.result.deliverables),
        vec!["https://example.com/one"]
    );
    assert!(snap_a.result.decisions.is_empty());
    assert_eq!(snap_a.result.verified.len(), 1);
    let v1 = &snap_a.result.verified[0];
    assert_eq!(
        (v1.key.as_str(), v1.what.as_str(), v1.outcome),
        ("V-1", "Check A", VerifiedAgentOutcome::Pass)
    );
    assert_eq!(v1.evidence, None);
    assert_eq!(v1.checkpoint.as_deref(), Some(first.checkpoint.id.as_str()));
    assert!(snap_a.result.open.is_empty());
    assert_eq!(snap_a.result.next, None);
    assert_eq!(snap_a.result.confidence, None);
    assert_eq!(
        snap_a.result.empty_sections,
        vec![
            ResultSection::Decisions,
            ResultSection::Open,
            ResultSection::Next,
            ResultSection::Confidence,
        ]
    );
    assert_eq!(
        snap_a.added,
        first.checkpoint.result.as_ref().unwrap().added
    );
    assert_eq!(snap_a.notes_since, 1);
}

fn assert_snapshot_b(snap_b: &CheckpointResult, first_id: &str, second: &CheckpointAdded) {
    let second_id = second.checkpoint.id.as_str();
    assert_eq!(snap_b.result.headline.as_deref(), Some("Result B"));
    assert_eq!(
        deliverable_links(&snap_b.result.deliverables),
        vec!["https://example.com/one", "https://example.com/two"]
    );
    assert_snapshot_b_sections(&snap_b.result, first_id, second_id);
    assert_eq!(snap_b.result.next.as_deref(), Some("Next B"));
    assert_eq!(
        snap_b.result.confidence,
        Some(ResultConfidence {
            level: ConfidenceLevel::High,
            reason: "Ready".to_owned(),
        })
    );
    assert!(snap_b.result.empty_sections.is_empty());
    assert_eq!(
        snap_b.added,
        second.checkpoint.result.as_ref().unwrap().added
    );
    assert_eq!(snap_b.notes_since, 0);
}

fn assert_snapshot_b_sections(result: &lorebay_core::TaskResult, first_id: &str, second_id: &str) {
    let decisions: Vec<_> = result
        .decisions
        .iter()
        .map(|d| (d.choice.as_str(), d.checkpoint.as_deref()))
        .collect();
    assert_eq!(
        decisions,
        vec![
            ("Mid decision", Some(first_id)),
            ("Decision B", Some(second_id))
        ]
    );
    let verified: Vec<_> = result
        .verified
        .iter()
        .map(|v| {
            (
                v.key.as_str(),
                v.what.as_str(),
                v.outcome,
                v.checkpoint.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        verified,
        vec![
            ("V-1", "Check A", VerifiedAgentOutcome::Pass, Some(first_id)),
            (
                "V-2",
                "Check B",
                VerifiedAgentOutcome::NotRun,
                Some(second_id)
            ),
        ]
    );
    let open: Vec<_> = result
        .open
        .iter()
        .map(|o| (o.kind, o.text.as_str(), o.checkpoint.as_deref()))
        .collect();
    assert_eq!(open, vec![(OpenNoteKind::Note, "Open B", Some(second_id))]);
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
        spend: None,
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

fn complete_result() -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Complete".to_owned()))
            .decisions(vec![DecisionInput::builder().choice("Choice").build()])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Check")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .evidence(Some("Passed".to_owned()))
                    .build(),
            ])
            .open(vec![OpenNoteInput::builder().text("Open").build()])
            .next(Some("Next".to_owned()))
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

fn passage_result(file_key: &str) -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("With passage".to_owned()))
            .open(vec![
                OpenNoteInput::builder()
                    .text("Check line 2")
                    .passage(Some(
                        NotePassageInput::builder()
                            .file(file_key.to_owned())
                            .version(1)
                            .start(2)
                            .end(2)
                            .quote("b")
                            .build(),
                    ))
                    .build(),
            ])
            .build(),
    )
    .unwrap()
}

async fn upload_markdown(fixture: &Fixture, task: &CreatedTask) -> AgentFileStore {
    let content = b"a\nb\nc\n";
    let file = fixture
        .state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &fixture.streams,
                &fixture.agent,
                target(task),
                NewAgentFileStore {
                    file: NewAgentFile::builder()
                        .file_name(AgentFileName::try_from("notes.md".to_owned()).unwrap())
                        .summary(AgentFileSummary::try_from("Notes".to_owned()).unwrap())
                        .build(),
                    size: content.len() as u64,
                },
            )
            .await
        })
        .await
        .unwrap();
    helpers::put(fixture, &file, content).await;
    helpers::complete(
        &fixture.state,
        &fixture.streams,
        &fixture.agent,
        target(task),
        &file.id,
    )
    .await
    .unwrap();
    file
}
