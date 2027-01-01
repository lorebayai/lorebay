use std::env;
use std::io::{Cursor, Read};
use std::sync::Arc;
use std::time::SystemTime;

use chrono::DateTime;
use lorebay_core::{
    AskApproval, CheckpointHeadline, CreatedTask, DecisionInput, ExportScope, GoalBlock,
    GoalHealthValue, HistoryPageInput, LibraryState, NewCheckpoint, NewGoalGate, NewGoalUpdate,
    PursuitTarget, RequestRead, RequestWords, TaskChanges, TaskEnding, TaskFinishInput,
    TaskOutlineContent, TaskOutlineInput, TaskResultDraft, TaskResultInput, TaskTitle,
    add_checkpoint, add_goal_update, ask_approval, block_goal, change_goal_health, change_task,
    erase_record_field, finish_task, get_goal, pursue_goal, read_export_content,
    read_person_request, read_task_by_id, read_task_history, read_task_outline,
    resolve_operator_record, set_goal,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use uuid::Uuid;
use zip::ZipArchive;

use super::Snaps;
use crate::agent_file_stores::support::{StoreFixture, bytes};
use crate::exports::{build_export, fresh_state};
use crate::goals::input as goal_input;
use crate::helpers::{
    Fixture, Gates, SPACE, admit, append, new_task, target, with_local_blob_stores,
};
use crate::task_claims::StepClock;

#[tokio::test]
async fn backup_restore_replays_record_field_without_overwriting_later_edits() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_derived_checkpoint_headline_when_later_checkpoint_exists() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_checkpoint_copy(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_replaced_draft_result_sections() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_replaced_draft_children(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_checkpoint_snapshot_into_earlier_draft_only() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_checkpoint_snapshot_draft(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_goal_update_stopped_into_pursuit() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_goal_update_stopped(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_gate_wording_into_approval_snapshot() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_gate_approval_snapshot(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_goal_update_headline_into_captured_period_health() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_goal_update_period_health(store).await).await;
}

#[tokio::test]
async fn backup_restore_replays_blocked_request_prompt_into_period_health() {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        return;
    }
    with_local_blob_stores(async |store| scenario_blocked_request_period_health(store).await).await;
}

async fn erase_field(state: &LibraryState, db: &DatabaseConnection, target: &str, field: &str) {
    let record = resolve_operator_record(db, target).await.unwrap();
    state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                field,
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
}

async fn scenario_goal_update_period_health(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    let (state, clock) = period_health_state(f, &h);
    let update_id = seed_captured_period_update(&state, &clock, f).await;
    let exports = fresh_state(store, Gates::default());
    let before_export = build_export(store, &exports, &f.person, ExportScope::Space(SPACE)).await;
    let (between, restored) = snaps.take(&f.database).await;
    erase_field(&state, &f.database, &update_id.to_string(), "headline").await;
    assert_period_history_erased(
        &state,
        f,
        "says at risk · Erased by the server's operator",
        "Secret period headline",
    )
    .await;
    assert_period_exports_erased(
        store,
        &exports,
        &before_export.id.to_string(),
        "says at risk · Erased by the server's operator",
        "Secret period headline",
    )
    .await;
    assert_eq!(snaps.replay(&between).await, 1);
    assert_period_history_erased(
        &restored,
        f,
        "says at risk · Erased by the server's operator",
        "Secret period headline",
    )
    .await;
}

async fn scenario_blocked_request_period_health(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    let (state, clock) = period_health_state(f, &h);
    let req_id = seed_captured_blocked_period(&state, &clock, f).await;
    let exports = fresh_state(store, Gates::default());
    let before_export = build_export(store, &exports, &f.person, ExportScope::Space(SPACE)).await;
    let (between, restored) = snaps.take(&f.database).await;
    erase_field(&state, &f.database, &req_id.to_string(), "prompt").await;
    let expected = ": 'Erased by the server's operator";
    assert_period_history_erased(&state, f, expected, "Secret block prompt").await;
    assert_period_exports_erased(
        store,
        &exports,
        &before_export.id.to_string(),
        expected,
        "Secret block prompt",
    )
    .await;
    assert_eq!(snaps.replay(&between).await, 1);
    assert_period_history_erased(&restored, f, expected, "Secret block prompt").await;
}

fn period_health_state(f: &Fixture, h: &super::Harness) -> (LibraryState, Arc<StepClock>) {
    let clock = Arc::new(StepClock::at(SystemTime::from(
        DateTime::parse_from_rfc3339("2026-12-01T12:00:00Z").unwrap(),
    )));
    let state = f.state_with(Gates {
        caller: Some(h.resolver.clone()),
        clock: Some(clock.clone()),
        personal_context_erasure: Some(f.personal_context_erasure.clone()),
        ..Gates::default()
    });
    (state, clock)
}

async fn seed_captured_period_update(state: &LibraryState, clock: &StepClock, f: &Fixture) -> Uuid {
    admit(state, &f.agent, SPACE).await;
    let mut goal = goal_input();
    goal.due.clear();
    goal.period = Some("day".into());
    state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    state
        .run_write(async |w| pursue_goal(w, &f.agent, target).await)
        .await
        .unwrap();
    let update = NewGoalUpdate {
        headline: Some("Secret period headline".into()),
        health: Some(GoalHealthValue::AtRisk),
        ..NewGoalUpdate::default()
    };
    let recorded = state
        .run_write(async |w| add_goal_update(w, &f.agent, target, update).await)
        .await
        .unwrap();
    advance_past_period(state, clock).await;
    recorded.id
}

async fn seed_captured_blocked_period(
    state: &LibraryState,
    clock: &StepClock,
    f: &Fixture,
) -> Uuid {
    admit(state, &f.agent, SPACE).await;
    let mut goal = goal_input();
    goal.due.clear();
    goal.period = Some("day".into());
    state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    state
        .run_write(async |w| pursue_goal(w, &f.agent, target).await)
        .await
        .unwrap();
    let block = GoalBlock::builder()
        .on(&f.person.person_id)
        .needs("Secret block prompt")
        .build();
    let goal = state
        .run_write(async |w| block_goal(w, &f.agent, target, block).await)
        .await
        .unwrap();
    let req_id = match &goal.waiting[0] {
        RequestRead::Full(wait) => Some(wait.request.id),
        RequestRead::Waiting { .. } => None,
    }
    .unwrap();
    advance_past_period(state, clock).await;
    req_id
}

async fn advance_past_period(state: &LibraryState, clock: &StepClock) {
    clock.advance(72 * 3600);
    let mut after = None;
    loop {
        after = state
            .run_write(async |w| change_goal_health(w, after).await)
            .await
            .unwrap();
        if after.is_none() {
            break;
        }
    }
}

async fn assert_period_history_erased(
    state: &LibraryState,
    f: &Fixture,
    expected: &str,
    absent: &str,
) {
    let goal = get_goal(state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    assert!(
        goal.goal.health.history[0].reason.contains(expected),
        "{:?}",
        goal.goal.health.history
    );
    assert!(!goal.goal.health.history[0].reason.contains(absent));
}

async fn assert_period_exports_erased(
    store: &StoreFixture,
    exports: &LibraryState,
    before_export_id: &str,
    expected: &str,
    absent: &str,
) {
    let f = &store.fixture;
    let refused =
        read_export_content(exports, &store.streams, &f.person, before_export_id, None).await;
    assert_eq!(
        refused.err().unwrap().problem().unwrap().code.code,
        "export.voided"
    );
    let fresh_export = build_export(store, exports, &f.person, ExportScope::Space(SPACE)).await;
    let downloaded = read_export_content(
        exports,
        &store.streams,
        &f.person,
        &fresh_export.id.to_string(),
        None,
    )
    .await
    .unwrap();
    let mut zip = ZipArchive::new(Cursor::new(bytes(downloaded).await)).unwrap();
    let mut archive_text = String::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).unwrap();
        entry.read_to_string(&mut archive_text).unwrap();
    }
    assert!(archive_text.contains(expected), "{archive_text}");
    assert!(!archive_text.contains(absent), "{archive_text}");
}

async fn scenario_gate_approval_snapshot(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let mut goal = goal_input();
    goal.gates = vec![NewGoalGate {
        wording: "Secret gate wording".into(),
        person: f.person.person_id.clone(),
    }];
    let created = h
        .state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    let input = AskApproval::builder()
        .goal("G-1".to_owned())
        .gate("1".to_owned())
        .action("Ship release")
        .build();
    let asked = h
        .state
        .run_write(async |w| ask_approval(w, &f.agent, SPACE, input).await)
        .await
        .unwrap();
    let (between, restored) = snaps.take(&f.database).await;
    erase_field(
        &h.state,
        &f.database,
        &created.id.to_string(),
        "gates.1.wording",
    )
    .await;
    assert_eq!(snaps.replay(&between).await, 1);
    let key = asked.request.details.key.as_deref().unwrap();
    let req = read_person_request(&restored, &f.person, SPACE, key)
        .await
        .unwrap();
    assert!(
        matches!(
            req.details.words,
            Some(RequestWords::Approval(ref words))
                if words.gate.as_deref().is_some_and(|gate| {
                    gate.contains("Erased by the server's operator")
                        && !gate.contains("Secret gate wording")
                })
        ),
        "{:?}",
        req.details.words
    );
}

async fn scenario_goal_update_stopped(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let goal = goal_input();
    h.state
        .run_write(async |w| set_goal(w, &f.person, SPACE, goal).await)
        .await
        .unwrap();
    let target = PursuitTarget {
        path_space: Some(SPACE),
        goal_id: "G-1",
    };
    h.state
        .run_write(async |w| pursue_goal(w, &f.agent, target).await)
        .await
        .unwrap();
    let update = NewGoalUpdate {
        headline: Some("Stopped early".into()),
        health: Some(GoalHealthValue::AtRisk),
        stopped: Some("Secret stopped reason".into()),
        ..NewGoalUpdate::default()
    };
    let recorded = h
        .state
        .run_write(async |w| add_goal_update(w, &f.agent, target, update).await)
        .await
        .unwrap();
    let (between, restored) = snaps.take(&f.database).await;
    erase_field(&h.state, &f.database, &recorded.id.to_string(), "stopped").await;
    assert_eq!(snaps.replay(&between).await, 1);
    let read = get_goal(&restored, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    let released = read.goal.released.unwrap();
    assert!(
        released
            .reason
            .starts_with("Erased by the server's operator"),
        "{}",
        released.reason
    );
    assert!(!released.reason.contains("Secret stopped reason"));
}

async fn scenario_checkpoint_copy(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let task = new_task(&h.state, &f.agent, "Task with checkpoints").await;
    let cp_a = append(&h.state, &f.agent, &task, "Secret checkpoint A").await;
    let (between, restored) = snaps.take(&f.database).await;
    let _cp_b = append(&h.state, &f.agent, &task, "Clean checkpoint B").await;
    let record = resolve_operator_record(&f.database, &cp_a.checkpoint.id)
        .await
        .unwrap();
    h.state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                "headline",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&between).await, 1);
    let read = read_task_by_id(&restored, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        read.task
            .latest_checkpoint
            .unwrap()
            .headline
            .starts_with("Erased by the server's operator")
    );
}

async fn draft_decision(state: &LibraryState, f: &Fixture, task: &CreatedTask, next: Option<&str>) {
    let draft = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Secret draft choice")
                    .build(),
            ])
            .next(next.map(str::to_owned))
            .build(),
    )
    .unwrap();
    state
        .run_write(async |w| {
            change_task(
                w,
                &f.agent,
                target(task),
                TaskChanges::builder().result(Some(draft)).build(),
            )
            .await
        })
        .await
        .unwrap();
}

async fn finish_replaced_draft(state: &LibraryState, f: &Fixture, task: &CreatedTask) -> String {
    let done = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished".to_owned()))
            .decisions(vec![
                DecisionInput::builder()
                    .choice("Secret draft choice")
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    state
        .run_write(async |w| {
            finish_task(
                w,
                &f.agent,
                target(task),
                TaskFinishInput::builder()
                    .result(done)
                    .ending(TaskEnding::Done)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let outline = read_task_outline(
        state,
        &f.person,
        SPACE,
        &task.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    outline
        .objects
        .into_iter()
        .find_map(|o| matches!(o.content, TaskOutlineContent::Result(_)).then_some(o.id))
        .unwrap()
}

async fn scenario_replaced_draft_children(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let task = new_task(&h.state, &f.agent, "Task with draft").await;
    draft_decision(&h.state, f, &task, None).await;
    let (before_replace, restored) = snaps.take(&f.database).await;
    draft_decision(&h.state, f, &task, Some("Follow up")).await;
    let result_id = finish_replaced_draft(&h.state, f, &task).await;
    let record = resolve_operator_record(&f.database, &result_id)
        .await
        .unwrap();
    h.state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                "decisions.1.choice",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&before_replace).await, 1);
    let read = read_task_by_id(&restored, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        read.task.result.unwrap().decisions[0]
            .choice
            .starts_with("Erased by the server's operator")
    );
}

fn draft_input(headline: &str, choice: &str) -> TaskResultInput {
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some(headline.to_owned()))
            .decisions(vec![DecisionInput::builder().choice(choice).build()])
            .build(),
    )
    .unwrap()
}

async fn draft_with_headline_and_decision(
    state: &LibraryState,
    f: &Fixture,
    task: &CreatedTask,
    (headline, choice): (&str, &str),
) {
    let draft = draft_input(headline, choice);
    state
        .run_write(async |w| {
            change_task(
                w,
                &f.agent,
                target(task),
                TaskChanges::builder().result(Some(draft)).build(),
            )
            .await
        })
        .await
        .unwrap();
}

async fn checkpoint_with_result(
    state: &LibraryState,
    f: &Fixture,
    task: &CreatedTask,
    (cp_headline, headline, choice): (&str, &str, &str),
) -> Uuid {
    let draft = draft_input(headline, choice);
    let input = NewCheckpoint::builder()
        .headline(CheckpointHeadline::try_from(cp_headline.to_owned()).unwrap())
        .body(None)
        .steps(None)
        .result(Some(draft))
        .build();
    let added = state
        .run_write(async |w| add_checkpoint(w, &f.agent, target(task), input).await)
        .await
        .unwrap();
    let cp_id = Uuid::parse_str(&added.checkpoint.id).unwrap();
    f.database
        .query_one(
            Query::select()
                .column(Alias::new("id"))
                .from(Alias::new("space_task_result"))
                .and_where(Expr::col(Alias::new("checkpoint_id")).eq(cp_id)),
        )
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn scenario_checkpoint_snapshot_draft(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let task = new_task(&h.state, &f.agent, "Task with snapshot").await;
    draft_with_headline_and_decision(&h.state, f, &task, ("Secret headline", "Secret choice"))
        .await;
    let (pre_checkpoint, restored_pre) = snaps.take(&f.database).await;
    let snapshot_id = checkpoint_with_result(
        &h.state,
        f,
        &task,
        ("Checkpoint 1", "Secret headline", "Secret choice"),
    )
    .await;
    draft_with_headline_and_decision(
        &h.state,
        f,
        &task,
        ("Clean live headline", "Clean live choice"),
    )
    .await;
    let (post_checkpoint, restored_post) = snaps.take(&f.database).await;
    let record = resolve_operator_record(&f.database, &snapshot_id.to_string())
        .await
        .unwrap();
    for field in ["headline", "decisions.1.choice"] {
        h.state
            .run_write(async |w| {
                erase_record_field(
                    w,
                    &record,
                    field,
                    (Uuid::now_v7(), lorebay_types::now_millis()?),
                )
                .await
            })
            .await
            .unwrap();
    }
    assert_eq!(snaps.replay(&pre_checkpoint).await, 2);
    assert_pre_checkpoint_replay(&restored_pre, f, &task).await;
    assert_eq!(snaps.replay(&post_checkpoint).await, 2);
    assert_post_checkpoint_replay(&restored_post, f, &task).await;
}

async fn assert_pre_checkpoint_replay(
    restored_pre: &LibraryState,
    f: &Fixture,
    task: &CreatedTask,
) {
    let pre_read = read_task_by_id(restored_pre, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    let pre_result = pre_read.task.result.unwrap();
    assert!(
        pre_result
            .headline
            .as_deref()
            .is_some_and(|h| h.starts_with("Erased by the server's operator"))
    );
    assert!(
        pre_result.decisions[0]
            .choice
            .starts_with("Erased by the server's operator")
    );
}

async fn assert_post_checkpoint_replay(
    restored_post: &LibraryState,
    f: &Fixture,
    task: &CreatedTask,
) {
    let post_read = read_task_by_id(restored_post, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    let post_result = post_read.task.result.unwrap();
    assert_eq!(post_result.headline.as_deref(), Some("Clean live headline"));
    assert_eq!(post_result.decisions[0].choice, "Clean live choice");
    let history = read_task_history(
        restored_post,
        &f.person,
        target(task),
        HistoryPageInput::builder().build(),
    )
    .await
    .unwrap();
    let snap = &history.items[0].result.as_ref().unwrap().result;
    assert!(
        snap.headline
            .as_deref()
            .is_some_and(|h| h.starts_with("Erased by the server's operator"))
    );
    assert!(
        snap.decisions[0]
            .choice
            .starts_with("Erased by the server's operator")
    );
}

async fn scenario(store: &StoreFixture) {
    let f = &store.fixture;
    f.space().await;
    let (h, mut snaps) = Snaps::setup(f);
    admit(&h.state, &f.agent, SPACE).await;
    let (before_task, _) = snaps.take(&f.database).await;
    let task = new_task(&h.state, &f.agent, "Private words").await;
    let exports = fresh_state(store, Gates::default());
    let export = build_export(store, &exports, &f.person, ExportScope::Space(SPACE)).await;
    let (before_erase, restored) = snaps.take(&f.database).await;
    let record = resolve_operator_record(&f.database, task.task_id.expose())
        .await
        .unwrap();
    h.state
        .run_write(async |w| {
            erase_record_field(
                w,
                &record,
                "title",
                (Uuid::now_v7(), lorebay_types::now_millis()?),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(snaps.replay(&before_erase).await, 1);
    let read = read_task_by_id(&restored, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        read.task
            .title
            .starts_with("Erased by the server's operator")
    );
    let refused = read_export_content(
        &restored,
        &store.streams,
        &f.person,
        &export.id.to_string(),
        None,
    )
    .await;
    assert_eq!(
        refused.err().unwrap().problem().unwrap().code.code,
        "export.voided"
    );
    assert_eq!(snaps.replay(&before_task).await, 1);
    let changes = TaskChanges::builder()
        .title(TaskTitle::try_from("New title".to_owned()).unwrap())
        .build();
    h.state
        .run_write(async |w| change_task(w, &f.agent, target(&task), changes).await)
        .await
        .unwrap();
    snaps.drain(&f.runtime).await;
    let read = read_task_by_id(&h.state, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert_eq!(read.task.title, "New title");
}
