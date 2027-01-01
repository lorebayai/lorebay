use lorebay_core::{
    AgentFileName, AgentFileStore, AgentFileSummary, AskQuestion, CheckpointAdded,
    CheckpointHeadline, CheckpointLack, CheckpointResult, CheckpointResultAdded, ConfidenceLevel,
    CreatedTask, DecisionInput, Goal, GoalError, HistoryPageInput, LinkAddress, NewAgentFile,
    NewAgentFileLink, NewAgentFileStore, NewCheckpoint, NewPlanItem, NewPlanRevision, NewRoundUsed,
    NewTask, NotePassageInput, OpenNoteInput, OpenNoteKind, PersonRequestStatus, PursuitTarget,
    ResultConfidence, ResultDeliverable, ResultSection, ReturnTaskInput, TaskChanges, TaskEnding,
    TaskError, TaskFinishInput, TaskInclude, TaskReason, TaskResultDraft, TaskResultInput,
    TaskState, VerifiedAgentOutcome, VerifiedItemInput, add_checkpoint, ask_question, change_task,
    claim_task, create_task, decode_task_id, erase_record_field, finish_task, link_agent_file,
    pursue_goal, read_person_request, read_task, read_task_history, read_task_results,
    resolve_operator_record, return_task, revise_plan, set_goal, start_agent_file_store,
};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use uuid::Uuid;

use super::goals::input as goal_input;
use super::goals::rounds::{
    claim_and_finish_task, create_space_task, finish_planned_task, finished_result_id, goal_parent,
    used_version,
};
use super::helpers::{
    self, Fixture, SPACE, page, target, title, wait_for_events, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;

#[tokio::test]
async fn checkpoints_keep_result_snapshots_and_report_lacks() {
    with_sqlite(async |fixture, _| verify_checkpoint_snapshots(fixture).await).await;
    with_postgres(verify_checkpoint_snapshots).await;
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
async fn erase_draft_result_section_erases_checkpoint_snapshots() {
    with_sqlite(async |fixture, _| verify_draft_snapshot_erasure(fixture).await).await;
    with_postgres(verify_draft_snapshot_erasure).await;
}

#[tokio::test]
async fn erase_checkpoint_snapshot_keeps_newer_snapshots_and_draft() {
    with_sqlite(async |fixture, _| verify_snapshot_chronology(fixture).await).await;
    with_postgres(verify_snapshot_chronology).await;
}

#[tokio::test]
async fn erase_returned_draft_headline_clears_cached_task_headline() {
    with_sqlite(async |fixture, _| verify_returned_draft_headline_erasure(fixture).await).await;
    with_postgres(verify_returned_draft_headline_erasure).await;
}

#[tokio::test]
async fn erase_returned_draft_decision_erases_earlier_submitted_matches() {
    with_sqlite(async |fixture, _| verify_returned_draft_decision_erasure(fixture).await).await;
    with_postgres(verify_returned_draft_decision_erasure).await;
}

#[tokio::test]
async fn checkpoint_records_used_results_in_input_order() {
    async fn verify(fixture: &Fixture) -> anyhow::Result<()> {
        fixture.space().await;
        let goal = checkpoint_goal(fixture).await?;
        let agent = &fixture.agent;
        let state = &fixture.state;
        let parent = goal_parent(state, agent, "Review the work").await;
        let delivery = finish_planned_task(state, agent, &parent, "Check the delivery").await;
        let planned = finish_planned_task(state, agent, &parent, "Prepare notes").await;
        let checkpoint = checkpoint_uses(
            fixture,
            &parent,
            vec![
                used_version(&delivery.key),
                used_version(&planned.key),
                used_version(delivery.task_id.expose()),
            ],
        )
        .await?;
        let delivery_id = finished_result_id(fixture, &delivery.key).await?;
        let planned_id = finished_result_id(fixture, &planned.key).await?;
        let metadata = checkpoint_metadata(fixture, &checkpoint).await?;
        assert_eq!(metadata["goal_id"], json!(goal.id));
        assert_eq!(
            metadata["used_result_ids"],
            json!([delivery_id, planned_id])
        );
        let again = checkpoint_uses(fixture, &parent, vec![used_version(&delivery.key)]).await?;
        assert_eq!(
            checkpoint_metadata(fixture, &again).await?["used_result_ids"],
            json!([delivery_id])
        );
        let results =
            read_task_results(state, &fixture.person, SPACE, &delivery.key, page()).await?;
        assert_eq!(
            results.items[0]
                .used_by
                .as_ref()
                .map(|agent| agent.id.clone()),
            agent.agent_id().map(|id| id.to_string())
        );
        Ok(())
    }
    with_sqlite(async |fixture, _| verify(fixture).await.unwrap()).await;
    with_postgres(async |fixture| verify(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn checkpoint_refuses_result_from_adopted_task_without_planner() {
    async fn verify(fixture: &Fixture) -> anyhow::Result<()> {
        fixture.space().await;
        let goal = checkpoint_goal(fixture).await?;
        let state = &fixture.state;
        let agent = &fixture.agent;
        let parent = goal_parent(state, agent, "Review the work").await;
        let source = goal_parent(state, agent, "Check the delivery").await;
        let pursuit = PursuitTarget {
            path_space: Some(SPACE),
            goal_id: &goal.key,
        };
        state
            .run_write(async |write| pursue_goal(write, agent, pursuit).await)
            .await?;
        let revision = NewPlanRevision {
            reason: "Add the delivery check".into(),
            items: vec![NewPlanItem {
                task: Some(source.key.clone()),
                brief: Some("Check the delivered notes.".into()),
                ..NewPlanItem::default()
            }],
            ..NewPlanRevision::default()
        };
        state
            .run_write(async |write| revise_plan(write, agent, pursuit, revision).await)
            .await?;
        claim_and_finish_task(state, agent, &source, "Delivery checked").await;
        let refused = checkpoint_uses(
            fixture,
            &parent,
            vec![used_version(source.task_id.expose())],
        )
        .await;
        assert_use_refused(refused, "used.0.task");
        Ok(())
    }
    with_sqlite(async |fixture, _| verify(fixture).await.unwrap()).await;
    with_postgres(async |fixture| verify(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn checkpoint_refuses_result_planned_by_another_agent_of_same_person() {
    async fn verify(fixture: &Fixture) -> anyhow::Result<()> {
        fixture.space().await;
        checkpoint_goal(fixture).await?;
        let agent = &fixture.agent;
        let other = fixture.agent_named(&fixture.person, "Second planner").await;
        let target = goal_parent(&fixture.state, agent, "Review the work").await;
        let parent = goal_parent(&fixture.state, &other, "Prepare the work").await;
        let source = finish_planned_task(&fixture.state, &other, &parent, "Deliver notes").await;
        let refused = checkpoint_uses(fixture, &target, vec![used_version(&source.key)]).await;
        assert_use_refused(refused, "used.0.task");
        Ok(())
    }
    with_sqlite(async |fixture, _| verify(fixture).await.unwrap()).await;
    with_postgres(async |fixture| verify(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn checkpoint_refuses_result_from_another_goal() {
    async fn verify(fixture: &Fixture) -> anyhow::Result<()> {
        fixture.space().await;
        let goal = checkpoint_goal(fixture).await?;
        let other = checkpoint_goal(fixture).await?;
        let state = &fixture.state;
        let agent = &fixture.agent;
        let target = goal_parent(state, agent, "Review the work").await;
        assert_ne!(goal.id, other.id);
        let new = NewTask::builder()
            .title(title("Prepare the work"))
            .goal(Some(other.key))
            .build();
        let parent = state
            .run_write(async |write| create_task(write, agent, SPACE, new).await)
            .await?;
        let source = finish_planned_task(state, agent, &parent, "Deliver notes").await;
        assert_use_refused(
            checkpoint_uses(fixture, &target, vec![used_version(&source.key)]).await,
            "used.0.task",
        );
        Ok(())
    }
    with_sqlite(async |fixture, _| verify(fixture).await.unwrap()).await;
    with_postgres(async |fixture| verify(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn checkpoint_refuses_foreign_source_without_marking_valid_result() {
    async fn verify(fixture: &Fixture) -> anyhow::Result<()> {
        fixture.space().await;
        checkpoint_goal(fixture).await?;
        let state = &fixture.state;
        let agent = &fixture.agent;
        let target_task = goal_parent(state, agent, "Review the work").await;
        let source = finish_planned_task(state, agent, &target_task, "Deliver notes").await;
        let other = other_tenant(fixture).await;
        let foreign = create_space_task(fixture, &other, "foreign", "Other work").await;
        let refused = checkpoint_uses(
            fixture,
            &target_task,
            vec![used_version(&source.key), used_version(&foreign)],
        )
        .await;
        assert_use_refused(refused, "used.1.task");
        let results = read_task_results(state, &fixture.person, SPACE, &source.key, page()).await?;
        assert!(results.items[0].used_by.is_none());
        let history = read_task_history(
            state,
            agent,
            target(&target_task),
            HistoryPageInput::builder().build(),
        )
        .await?;
        assert!(history.items.is_empty());
        Ok(())
    }
    with_sqlite(async |fixture, _| verify(fixture).await.unwrap()).await;
    with_postgres(async |fixture| verify(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn checkpoint_refuses_result_list_when_task_has_no_goal() {
    async fn verify(fixture: &Fixture) {
        fixture.space().await;
        let task = fixture.task("Review the work").await;
        assert_use_refused(
            checkpoint_uses(fixture, &task, vec![used_version(&task.key)]).await,
            "used",
        );
    }
    with_sqlite(async |fixture, _| verify(fixture).await).await;
    with_postgres(verify).await;
}

async fn checkpoint_goal(fixture: &Fixture) -> Result<Goal, GoalError> {
    fixture
        .state
        .run_write(async |write| set_goal(write, &fixture.person, SPACE, goal_input()).await)
        .await
}

async fn checkpoint_uses(
    fixture: &Fixture,
    task: &CreatedTask,
    used: Vec<NewRoundUsed>,
) -> Result<CheckpointAdded, TaskError> {
    let headline: CheckpointHeadline = "Review progress"
        .to_owned()
        .try_into()
        .map_err(anyhow::Error::from)?;
    let input = NewCheckpoint::builder()
        .headline(headline)
        .body(None)
        .steps(None)
        .used(used)
        .build();
    fixture
        .state
        .run_write(async |write| add_checkpoint(write, &fixture.agent, target(task), input).await)
        .await
}

fn assert_use_refused(result: Result<CheckpointAdded, TaskError>, expected: &str) {
    assert!(
        matches!(result, Err(TaskError::Goal(GoalError::Validation { ref field, .. })) if field == expected),
        "{result:?}"
    );
}

async fn checkpoint_metadata(
    fixture: &Fixture,
    checkpoint: &CheckpointAdded,
) -> anyhow::Result<serde_json::Map<String, Value>> {
    let id = Uuid::parse_str(&checkpoint.checkpoint.id)?;
    let matches = |event: &lorebay_core::Event| {
        event.kind == "task.checkpoint_added"
            && event
                .refs
                .record
                .as_ref()
                .is_some_and(|record| record.id == id)
    };
    wait_for_events(&fixture.database, 1, matches)
        .await?
        .into_iter()
        .find(matches)
        .map(|event| event.metadata)
        .ok_or_else(|| anyhow::anyhow!("Missing checkpoint event for {id}"))
}

async fn draft_result_id(fixture: &Fixture, task: &CreatedTask) -> Uuid {
    fixture
        .database
        .query_one(
            Query::select()
                .column((Alias::new("r"), Alias::new("id")))
                .from_as(Alias::new("space_task_result"), Alias::new("r"))
                .inner_join(
                    Alias::new("space_task"),
                    Expr::col((Alias::new("r"), Alias::new("task_id")))
                        .equals((Alias::new("space_task"), Alias::new("id"))),
                )
                .and_where(
                    Expr::col((Alias::new("space_task"), Alias::new("random_id")))
                        .eq(decode_task_id(task.task_id.expose()).unwrap()),
                )
                .and_where(Expr::col((Alias::new("r"), Alias::new("version"))).eq(0))
                .and_where(Expr::col((Alias::new("r"), Alias::new("checkpoint_id"))).is_null()),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn snapshot_result_id(fixture: &Fixture, checkpoint_id: &str) -> Uuid {
    let cp = Uuid::parse_str(checkpoint_id).unwrap();
    fixture
        .database
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("space_task_result"))
                .and_where(Expr::col(Alias::new("checkpoint_id")).eq(cp)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn verify_snapshot_chronology(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Snapshot chronology").await;
    let first = checkpoint_with(fixture, &task, "First draft", result_b()).await;
    change_result(fixture, &task, between_a_and_b()).await;
    let _second = checkpoint_with(fixture, &task, "Second draft", result_b()).await;
    change_result(fixture, &task, result_c()).await;
    let snap_id = snapshot_result_id(fixture, &first.checkpoint.id).await;
    let record = resolve_operator_record(&fixture.database, &snap_id.to_string())
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            erase_record_field(
                write,
                &record,
                "headline",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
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
    assert_eq!(
        history.items[1]
            .result
            .as_ref()
            .unwrap()
            .result
            .headline
            .as_deref(),
        Some("Result B"),
    );
    let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap();
    assert_eq!(
        read.task.result.as_ref().unwrap().headline.as_deref(),
        Some("Result C")
    );
    finish_done(fixture, &task).await;
    let finished = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap();
    assert_eq!(
        finished.task.result.as_ref().unwrap().headline.as_deref(),
        Some("Result C")
    );
}

async fn verify_returned_draft_headline_erasure(fixture: &Fixture) {
    fixture.space().await;
    let task = setup_returned_task(fixture, "Returned draft headline", result_a()).await;
    change_result(fixture, &task, result_c()).await;
    let draft_id = draft_result_id(fixture, &task).await;
    erase_result_field(fixture, draft_id, "headline").await;
    finish_done(fixture, &task).await;
    let read = read_task(&fixture.state, &fixture.person, SPACE, &task.key, None)
        .await
        .unwrap();
    let headline = read
        .task
        .result
        .as_ref()
        .and_then(|r| r.headline.as_deref())
        .unwrap_or("");
    assert!(
        headline.starts_with("Erased by the server's operator"),
        "{headline}"
    );
}

async fn verify_returned_draft_decision_erasure(fixture: &Fixture) {
    fixture.space().await;
    let task = setup_returned_task(fixture, "Returned draft decision", result_b()).await;
    change_result(fixture, &task, between_a_and_b()).await;
    let draft_id = draft_result_id(fixture, &task).await;
    erase_result_field(fixture, draft_id, "decisions.1.choice").await;
    let versions = read_task_results(&fixture.state, &fixture.person, SPACE, &task.key, page())
        .await
        .unwrap();
    let submitted = &versions.items[0].result;
    assert!(
        submitted.decisions[0]
            .choice
            .starts_with("Erased by the server's operator"),
        "{}",
        submitted.decisions[0].choice
    );
    assert_eq!(submitted.decisions[1].choice, "Decision B");
}

async fn setup_returned_task(
    fixture: &Fixture,
    title: &str,
    first_result: TaskResultInput,
) -> CreatedTask {
    let task = fixture.task(title).await;
    change_result(fixture, &task, first_result).await;
    finish_done(fixture, &task).await;
    let ret = ReturnTaskInput::builder()
        .version(1)
        .reason(TaskReason::try_from("Revise".to_owned()).unwrap())
        .build();
    fixture
        .state
        .run_write(async |write| return_task(write, &fixture.person, target(&task), ret).await)
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| claim_task(write, &fixture.agent, target(&task)).await)
        .await
        .unwrap();
    task
}

async fn finish_done(fixture: &Fixture, task: &CreatedTask) {
    let input = TaskFinishInput::builder().ending(TaskEnding::Done).build();
    fixture
        .state
        .run_write(async |write| finish_task(write, &fixture.agent, target(task), input).await)
        .await
        .unwrap();
}

async fn erase_result_field(fixture: &Fixture, result_id: Uuid, field: &str) {
    let record = resolve_operator_record(&fixture.database, &result_id.to_string())
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            erase_record_field(
                write,
                &record,
                field,
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
}

async fn verify_draft_snapshot_erasure(fixture: &Fixture) {
    fixture.space().await;
    let task = fixture.task("Draft snapshot erase").await;
    checkpoint_with(fixture, &task, "First draft", result_b()).await;
    let draft_id = draft_result_id(fixture, &task).await;
    let record = resolve_operator_record(&fixture.database, &draft_id.to_string())
        .await
        .unwrap();
    fixture
        .state
        .run_write(async |write| {
            erase_record_field(
                write,
                &record,
                "decisions.1.choice",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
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
    let choice = &history.items[0].result.as_ref().unwrap().result.decisions[0].choice;
    assert!(
        choice.starts_with("Erased by the server's operator"),
        "{choice}"
    );
}

async fn verify_checkpoint_stales_open_request(fixture: &Fixture) {
    fixture.space().await;
    assert!(checkpoint_goal(fixture).await.is_ok());
    let task = goal_parent(&fixture.state, &fixture.agent, "Stale request").await;
    let first = checkpoint_with(fixture, &task, "First draft", result_c()).await;
    assert!(
        checkpoint_metadata(fixture, &first)
            .await
            .is_ok_and(|metadata| {
                !metadata.contains_key("goal_id") && !metadata.contains_key("used_result_ids")
            })
    );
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
        used: Vec::new(),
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
