use std::sync::Arc;

use lorebay_core::PageArgument::{Json, Text};
use lorebay_core::{
    AskQuestion, ConfidenceLevel, DecisionInput, DeclineSuggestionInput, GoalAnswer, GoalBlock,
    GoalChanges, GoalError, GoalHealthValue, GoalOutlineTextInput as Input, NewGoalBudget,
    NewPlanItem, NewPlanRevision, NewRoundFound, NotePassageInput, OpenNoteInput, OpenNoteKind,
    ProposedGoalChange, RequestAnswer, ResultConfidence, SUGGESTIONS_SURFACE, SuggestTaskInput,
    SuggestionAnchorInput, SuggestionTarget, TaskEnding, TaskFinishInput, TaskNote,
    TaskResultDraft, TaskResultInput, VerifiedAgentOutcome, VerifiedItemInput, VerifyTaskInput,
    answer_goal, answer_request, ask_question, block_goal, change_goal, decline_suggestion,
    deliver_ordinary_arrivals, finish_task, get_goal_bearings, propose_goal_change,
    read_goal_outline_text as outline, record_agent_call, set_goal, suggest_goal, verify_task,
};
use serde_json::json;

use super::databases;
use super::findings::{pass, pass_fail, reading, record, start, team};
use super::plans::revise;
use super::pursuit::{at, drop_key, release};
use super::rounds::{goal_parent, round_input, send_round};
use super::updates::{report, send};
use crate::helpers::{Fixture, Gates, SPACE, target};
use crate::request_reads::RequestReadExt;

#[tokio::test]
async fn text_has_two_chapters_and_identical_words_for_every_reader() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        record(&t, &t.quill, "C-1", pass()).await;
        let mut round = round_input("Drafted launch email");
        round.found = vec![NewRoundFound {
            words: "Found partner contact".into(),
            evidence_link: None,
        }];
        send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
        send(&t.state, &t.quill, report(GoalHealthValue::OffTrack))
            .await
            .unwrap();
        let agent = outline(&t.state, &t.quill, at("G-1"), Input::default())
            .await
            .unwrap();
        assert_eq!(agent.chapters.len(), 2);
        assert!(agent.text.contains("off track"), "{}", agent.text);
        assert!(agent.text.contains("Terms v1"));
        assert!(
            agent.text.contains("Found partner contact"),
            "{}",
            agent.text
        );
        assert!(agent.text.contains("Chapter 1") && agent.text.contains("Chapter 2"));
        for caller in [&f.person, &t.ana] {
            let human = outline(&t.state, caller, at("G-1"), Input::default())
                .await
                .unwrap();
            assert_eq!(agent.revision, human.revision);
            assert_eq!(
                agent
                    .text
                    .replace(" (you)", "")
                    .replace(" · you say it passes", ""),
                human.text
            );
        }
        assert!(agent.text.contains(" (you)"));
    })
    .await;
}

#[tokio::test]
async fn text_health_reasons_use_current_terms_after_budget_changes() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = super::pursuit::clocked(f);
        let mut terms = super::input();
        let budget = NewGoalBudget {
            amount: 100.0,
            unit: "USD".into(),
            words: None,
        };
        terms.budget = Some(budget.clone());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
            .await
            .unwrap();
        super::pursuit::pursue(&state, &f.agent, "G-1")
            .await
            .unwrap();
        super::health::spend_now(&state, &clock, &f.agent, 75.0).await;
        let changes = GoalChanges {
            version: 1,
            budget: Some(Some(NewGoalBudget {
                amount: 50.0,
                ..budget
            })),
            ..GoalChanges::default()
        };
        let changed = state
            .run_write(async |w| change_goal(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        assert_eq!(changed.health.reason, "Spend 150% of budget");
        let text = outline(&state, &f.agent, at("G-1"), Input::default())
            .await
            .unwrap();
        assert!(text.text.contains(&changed.health.reason), "{}", text.text);
    })
    .await;
}

#[tokio::test]
async fn text_due_dates_follow_projected_and_stored_period_zones() {
    databases(async |f| {
        let (initial, clock) = super::updates::setup(f, "daily").await;
        send(&initial, &f.agent, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let mut state = f.state_with(Gates {
            clock: Some(clock.clone()),
            person_time_zones: Some(Arc::new(super::updates::Zone("America/New_York"))),
            ..Gates::default()
        });
        for stored in [false, true] {
            if stored {
                clock.advance(2 * 24 * 3600);
                super::health::tick(&state).await;
                state = f.state_with(Gates {
                    clock: Some(clock.clone()),
                    person_time_zones: Some(Arc::new(super::updates::Zone("Asia/Tokyo"))),
                    ..Gates::default()
                });
            }
            let goal = super::pursuit::read(&state, &f.person, "G-1").await;
            assert_eq!(
                goal.next_update_due.unwrap().wire_value(),
                "2026-12-04T04:59:59.999Z"
            );
            let text = outline(&state, &f.person, at("G-1"), Input::default())
                .await
                .unwrap();
            assert!(text.text.contains("next update due Dec 3"), "{}", text.text);
        }
    })
    .await;
}

#[tokio::test]
async fn newest_text_keeps_the_stop_and_the_drop_at_the_end() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        send_round(&t.state, &t.quill, "G-1", round_input("Next chapter"))
            .await
            .unwrap();
        release(&t.state, &t.quill, "G-1", "Budget reached")
            .await
            .unwrap();
        drop_key(&t.state, &f.person, "G-1").await;
        let input = Input::builder().order(Some(Text("newest".into()))).build();
        let value = outline(&t.state, &t.ana, at("G-1"), input).await.unwrap();
        assert!(value.text.contains("newest first"));
        assert_eq!(
            value.chapters.iter().map(|c| c.number).collect::<Vec<_>>(),
            vec![2, 1]
        );
        assert!(value.text.contains("Budget reached"));
        assert!(value.text.contains("Dropped"), "{}", value.text);
    })
    .await;
}

fn rich_result_input(file_key: String) -> TaskResultInput {
    let passage = NotePassageInput::builder()
        .file(file_key)
        .version(1)
        .start(2)
        .end(2)
        .quote("b")
        .build();
    let decisions = vec![
        DecisionInput::builder()
            .choice("Use staged rollout")
            .reason(Some("Bounds risk".into()))
            .alternatives_ruled_out(Some("Single cutover".into()))
            .dead_ends(Some("Shared queue".into()))
            .build(),
    ];
    let verified = vec![
        VerifiedItemInput::builder()
            .what("Smoke suite passed")
            .outcome(VerifiedAgentOutcome::Pass)
            .evidence(Some("https://ci.example.com/smoke".into()))
            .build(),
    ];
    let open = vec![
        OpenNoteInput::builder()
            .text("Quoted caveat")
            .passage(Some(passage))
            .build(),
        OpenNoteInput::builder()
            .kind(OpenNoteKind::WatchFor)
            .text("Queue depth rises")
            .if_happens(Some("Pause batching".into()))
            .build(),
    ];
    let confidence = ResultConfidence::builder()
        .level(ConfidenceLevel::Medium)
        .reason("Canary pending")
        .build();
    TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some(format!(
                "Launch preparation delivered {}",
                "x".repeat(220)
            )))
            .decisions(decisions)
            .verified(verified)
            .open(open)
            .next(Some("Confirm webhook retries".into()))
            .confidence(Some(confidence))
            .build(),
    )
    .unwrap()
}

async fn finish_rich_result(
    f: &Fixture,
    t: &super::findings::Team,
    task: &lorebay_core::CreatedTask,
) {
    let file_key = super::outline::upload_goal_file(f, (&t.state, &t.quill), task).await;
    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(rich_result_input(file_key)))
        .build();
    t.state
        .run_write(async |w| finish_task(w, &t.quill, target(task), finish).await)
        .await
        .unwrap();
    let verify = VerifyTaskInput::builder()
        .pass(true)
        .evidence(Some("https://ci.example.com/verify".into()))
        .note(Some(
            TaskNote::try_from("Verified in staging".to_owned()).unwrap(),
        ))
        .build();
    t.state
        .run_write(async |w| verify_task(w, &t.ana, target(task), "V-1", verify).await)
        .await
        .unwrap();
}

async fn seed_closed_chapter_parts(f: &Fixture, t: &super::findings::Team) {
    let mut measured = reading(140.0);
    measured.note = Some("Measured before the rollout".into());
    record(t, &t.ana, "C-2", measured).await;
    record(t, &t.quill, "C-2", reading(118.0)).await;
    revise(
        &t.state,
        &t.quill,
        "G-1",
        NewPlanRevision::builder()
            .base(0)
            .reason("Plan delivery")
            .items(vec![NewPlanItem {
                title: Some("Draft email".into()),
                brief: Some("Draft the launch email".into()),
                ..NewPlanItem::default()
            }])
            .build(),
    )
    .await
    .unwrap();
    let mut round = round_input("Long account");
    round.decisions = vec![
        DecisionInput::builder()
            .choice("\u{754c}".repeat(10_000))
            .build(),
    ];
    send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
    let as_of = chrono::DateTime::<chrono::Utc>::from(lorebay_types::Clock::now(t.clock.as_ref()))
        .to_rfc3339();
    let mut update = report(GoalHealthValue::OnTrack);
    let task = super::tasks::start(&t.state, &t.quill, SPACE, "Delivered note", Some("G-1")).await;
    finish_rich_result(f, t, &task).await;
    update.plan = Some("Deliver the remaining work".into());
    update.verified.push(lorebay_core::GoalUpdateVerification {
        check: "C-1".into(),
        text: "Checked the complete release".into(),
    });
    update.remaining = Some("Publish the reviewed release".into());
    update.next = Some("Ask the owner to review".into());
    update.results.push(lorebay_core::NewRoundUsed {
        task: task.task_id.expose().to_owned(),
        version: 1,
    });
    update.spend = Some(
        serde_json::from_value(json!({"amount":12,"unit":"USD","basis":"metered","as_of":as_of}))
            .unwrap(),
    );
    send(&t.state, &t.quill, update).await.unwrap();
}

fn assert_closed_chapter_details(all: &str) {
    let full_tail = "x".repeat(220);
    for detail in [
        "Health: on track",
        "Plan: Deliver the remaining work",
        "C-1: Checked the complete release",
        "Remaining: Publish the reviewed release",
        "Next: Ask the owner to review",
        "Result: T-2 v1",
        full_tail.as_str(),
        "notes.md",
        "Use staged rollout",
        "Bounds risk",
        "Single cutover",
        "Shared queue",
        "Smoke suite passed",
        "https://ci.example.com/smoke",
        "Verified in staging",
        "https://ci.example.com/verify",
        "Quoted caveat",
        "v1 L2-2: b",
        "Queue depth rises",
        "Pause batching",
        "Next: Confirm webhook retries",
        "Confidence: medium — Canary pending",
        "140 ms",
        "118 ms",
        "Measured before the rollout",
        "https://ci.example.com/runs/4821",
    ] {
        assert!(all.contains(detail), "Missing {detail}: {all}");
    }
}

#[tokio::test]
async fn closed_chapter_parts_keep_dates_plan_and_spend_after_new_work_and_time() {
    databases(async |f| {
        let mut t = team(f).await;
        let mut texts = t.state.settings().core.texts.clone();
        texts.title = 1_000;
        t.state = f.state_with(Gates {
            texts: Some(texts),
            clock: Some(t.clock.clone()),
            ..Gates::default()
        });
        start(f, &t, vec![pass_fail("Ready"), super::target_check(None)]).await;
        seed_closed_chapter_parts(f, &t).await;
        let whole = outline(&t.state, &t.ana, at("G-1"), Input::default())
            .await
            .unwrap();
        assert!(
            whole
                .text
                .contains("T-2 result v1: Launch preparation delivered")
        );
        assert!(!whole.text.contains(&"x".repeat(220)));
        assert!(!whole.text.contains("Pause batching") && !whole.text.contains("Canary pending"));
        let input = Input::builder().chapter(Some(Json(json!(1)))).build();
        let first = outline(&t.state, &t.ana, at("G-1"), input.clone())
            .await
            .unwrap();
        assert!(first.parts > 1 && !first.chapters[0].dates.is_empty());
        assert!(first.text.contains("Spend:") && first.text.contains("+1"));
        assert_closed_chapter_details(&read_all_parts(&t, &t.ana, input.clone(), &first).await);
        let later = Input::builder()
            .chapter(Some(Json(json!(1))))
            .part(Some(Json(json!(2))))
            .revision(Some(Text(first.revision.clone())))
            .build();
        let before = outline(&t.state, &t.ana, at("G-1"), later.clone())
            .await
            .unwrap();
        send_round(&t.state, &t.quill, "G-1", round_input("New work"))
            .await
            .unwrap();
        t.clock.advance(24 * 3600);
        let after = outline(&t.state, &t.ana, at("G-1"), later).await.unwrap();
        assert_eq!(before.text, after.text);
        let reread = outline(&t.state, &t.ana, at("G-1"), input).await.unwrap();
        assert_eq!(first.text, reread.text);
    })
    .await;
}

async fn read_all_parts(
    t: &super::findings::Team,
    caller: &lorebay_core::Caller,
    base: Input,
    first: &lorebay_core::GoalOutlineText,
) -> String {
    let mut combined = first.text.clone();
    for part in 2..=first.parts {
        let next = outline(
            &t.state,
            caller,
            at("G-1"),
            Input {
                part: Some(Json(json!(part))),
                revision: Some(Text(first.revision.clone())),
                ..base.clone()
            },
        )
        .await
        .unwrap();
        assert_eq!(next.revision, first.revision);
        combined.push_str(&next.text);
    }
    combined
}

#[tokio::test]
async fn bearings_fetch_the_round_and_round_parts_remain_readable() {
    databases(async |f| {
        let mut t = team(f).await;
        let mut texts = t.state.settings().core.texts.clone();
        texts.title = 1_000;
        t.state = f.state_with(Gates {
            texts: Some(texts),
            clock: Some(t.clock.clone()),
            ..Gates::default()
        });
        start(f, &t, vec![pass_fail("Ready")]).await;
        let headline = format!("Keep the whole decision {}", "\u{754c}".repeat(300));
        let choice = "\u{754c}".repeat(10_000);
        let mut round = round_input(&headline);
        round.decisions = vec![DecisionInput::builder().choice(choice.clone()).build()];
        send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
        let bearings = get_goal_bearings(&t.state, &t.quill, at("G-1"))
            .await
            .unwrap();
        assert!(
            bearings
                .text
                .contains("ask for round 1 for the whole decision")
        );
        let selector = Input::builder().round(Some(Json(json!(1)))).build();
        let first = outline(&t.state, &t.ana, at("G-1"), selector.clone())
            .await
            .unwrap();
        assert!(first.parts > 1 && first.text.contains("ask for round 1, part 2"));
        for n in 2..=5 {
            send_round(
                &t.state,
                &t.quill,
                "G-1",
                round_input(&format!("Later {n}")),
            )
            .await
            .unwrap();
        }
        let combined = read_all_parts(&t, &t.ana, selector, &first).await;
        assert!(combined.contains(&headline));
        assert_eq!(
            combined.chars().filter(|c| *c == '\u{754c}').count(),
            300 + choice.chars().count()
        );
        let whole = outline(&t.state, &t.ana, at("G-1"), Input::default())
            .await
            .unwrap();
        assert!(!whole.text.contains(&headline));
    })
    .await;
}

#[tokio::test]
async fn waiting_parts_preserve_questions_and_refuse_an_answered_revision() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
        let mut request_id = String::new();
        for n in 0..5 {
            let question: AskQuestion = serde_json::from_value(json!({"to":t.sam.person_id(), "task_id":parent.task_id.expose(), "question":format!("Region {n}? {}", "\u{754c}".repeat(1_980))})).unwrap();
            request_id = t.state.run_write(async |w| ask_question(w, &t.quill, SPACE, question).await).await.unwrap().request.details.id.clone();
        }
        let first = outline(&t.state, &t.sam, at("G-1"), Input::default()).await.unwrap();
        assert_eq!(first.parts, 2);
        let later = Input::builder().part(Some(Json(json!(2)))).revision(Some(Text(first.revision.clone()))).build();
        let before = outline(&t.state, &t.sam, at("G-1"), later.clone()).await.unwrap();
        assert!(first.text.chars().count() <= 8_000 && before.text.chars().count() <= 8_000);
        assert_eq!(format!("{}{}", first.text, before.text).chars().filter(|c| *c == '\u{754c}').count(), 5 * 1_980);
        send_round(&t.state, &t.quill, "G-1", round_input("Unrelated work")).await.unwrap();
        let after = outline(&t.state, &t.sam, at("G-1"), later.clone()).await.unwrap();
        assert_eq!(before.text, after.text);
        assert_eq!(after.revision, first.revision);
        let malformed = Input { revision: Some(Text(format!("{}.invalid", first.revision.split_once('.').unwrap().0))), ..later.clone() };
        assert!(matches!(outline(&t.state, &t.sam, at("G-1"), malformed).await, Err(GoalError::Validation { field, .. }) if field == "revision"));
        let reversed = Input { order: Some(Text("newest".into())), ..later.clone() };
        assert!(matches!(outline(&t.state, &t.sam, at("G-1"), reversed).await, Err(GoalError::Validation { field, .. }) if field == "revision"));
        t.state.run_write(async |w| answer_request(w, &t.sam, SPACE, &request_id, RequestAnswer::builder().text(Some("Europe".into())).build()).await).await.unwrap();
        assert!(matches!(outline(&t.state, &t.sam, at("G-1"), later).await, Err(GoalError::Validation { field, .. }) if field == "revision"));
    }).await;
}

#[tokio::test]
async fn large_outline_lists_ten_unclaimed_tasks_inside_the_cap() {
    databases(async |f| {
        let mut t = team(f).await;
        let mut texts = t.state.settings().core.texts.clone();
        texts.title = 1_000;
        t.state = f.state_with(Gates { texts: Some(texts), clock: Some(t.clock.clone()), ..Gates::default() });
        start(f, &t, vec![pass_fail(&"Check wording ".repeat(140))]).await;
        for n in 0..30 {
            send_round(&t.state, &t.quill, "G-1", round_input(&format!("Round {n}"))).await.unwrap();
            send(&t.state, &t.quill, report(GoalHealthValue::OnTrack)).await.unwrap();
            t.clock.advance(7 * 24 * 3600);
        }
        let items = (0..200).map(|n| NewPlanItem { title: Some(format!("Item {n} {}", "\u{9577}".repeat(980))), brief: Some(format!("Brief {n}")), ..NewPlanItem::default() }).collect::<Vec<_>>();
        revise(&t.state, &t.quill, "G-1", NewPlanRevision::builder().base(0).reason("Deliver the plan").items(items).build()).await.unwrap();
        let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
        for n in 0..4 {
            let question: AskQuestion = serde_json::from_value(json!({"to":t.sam.person_id(), "task_id":parent.task_id.expose(), "question":format!("Region {n}? {}", "\u{754c}".repeat(1_680))})).unwrap();
            t.state.run_write(async |w| ask_question(w, &t.quill, SPACE, question).await).await.unwrap();
        }
        let first = outline(&t.state, &t.sam, at("G-1"), Input::default()).await.unwrap();
        let agent = outline(&t.state, &t.quill, at("G-1"), Input::default()).await.unwrap();
        assert_eq!(agent.revision, first.revision);
        assert_eq!(agent.text.replace(" (you)", "").replace(" · yours", ""), first.text);
        assert!(first.text.chars().count() <= 8_000, "{}", first.text.chars().count());
        assert_eq!(first.text.matches("· unclaimed · planned").count(), 10);
        assert!(first.text.contains("ask for chapter"));
        assert!(first.text.contains("more checks at"));
    }).await;
}

#[tokio::test]
async fn long_check_wordings_keep_rounds_in_whole_outline() {
    databases(async |f| {
        let t = team(f).await;
        let checks = (1..=4)
            .map(|n| pass_fail(&format!("Check {n} {}", "word ".repeat(190))))
            .collect();
        start(f, &t, checks).await;
        let long_found = "f".repeat(6_900);
        let mut first_round = round_input("First round");
        first_round.decisions = vec![DecisionInput::builder().choice("Keep rollout").build()];
        first_round.found = vec![NewRoundFound {
            words: long_found.clone(),
            evidence_link: None,
        }];
        send_round(&t.state, &t.quill, "G-1", first_round)
            .await
            .unwrap();
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        send_round(&t.state, &t.quill, "G-1", round_input("Newest round"))
            .await
            .unwrap();
        let whole = outline(&t.state, &t.ana, at("G-1"), Input::default())
            .await
            .unwrap();
        assert!(whole.text.contains("First round"), "{}", whole.text);
        assert!(whole.text.contains("Keep rollout"), "{}", whole.text);
        assert!(whole.text.contains("ask for round 1"), "{}", whole.text);
        assert!(whole.text.contains("Newest round"), "{}", whole.text);
        assert!(
            whole.text.contains("C-1") && whole.text.contains("C-4"),
            "{}",
            whole.text
        );
        let selector = Input::builder().chapter(Some(Json(json!(1)))).build();
        let ch = outline(&t.state, &t.ana, at("G-1"), selector.clone())
            .await
            .unwrap();
        let chapter_text = read_all_parts(&t, &t.ana, selector, &ch).await;
        assert!(chapter_text.contains("Check 1 word"), "{chapter_text}");
        assert!(chapter_text.contains(&long_found), "{chapter_text}");
    })
    .await;
}

async fn seed_rounds(t: &super::findings::Team, decisions: usize) {
    for n in 1..=6 {
        let headline = if n == 1 {
            "Launch round".into()
        } else {
            format!("Progress round {n}")
        };
        let mut round = round_input(&headline);
        round.decisions = (1..=decisions)
            .map(|d| {
                DecisionInput::builder()
                    .choice(format!("Step {d} {}", "detail ".repeat(24)))
                    .build()
            })
            .collect();
        send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
    }
}

#[tokio::test]
async fn waiting_goal_change_shows_rationale_and_difference() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        seed_rounds(&t, 4).await;
        let reworded = "Reworded check ".repeat(120);
        let change: ProposedGoalChange = serde_json::from_value(json!({
            "version": 1,
            "title": "Partner launch",
            "checks": [{"check": "C-1", "kind": "judgment", "decider": t.ana.person_id(), "wording": {"parts": [{"quoted": reworded}]}}],
            "rationale": "Match partner rollout scope"
        }))
        .unwrap();
        t.state
            .run_write(async |w| propose_goal_change(w, &t.quill, at("G-1"), change).await)
            .await
            .unwrap();
        let owner = outline(&t.state, &f.person, at("G-1"), Input::default())
            .await
            .unwrap();
        let agent = outline(&t.state, &t.quill, at("G-1"), Input::default())
            .await
            .unwrap();
        assert_eq!(owner.revision, agent.revision);
        assert_eq!(agent.text.replace(" (you)", ""), owner.text);
        assert!(owner.text.contains("Match partner rollout scope"), "{}", owner.text);
        assert!(owner.text.contains("Partner launch"), "{}", owner.text);
        assert!(owner.text.contains("→ ana"), "{}", owner.text);
        assert!(!owner.text.contains(t.ana.person_id()), "{}", owner.text);
        assert!(owner.text.contains(&reworded), "{}", owner.text);
        assert!(owner.text.contains("Launch round"), "{}", owner.text);
        let ch = outline(
            &t.state,
            &f.person,
            at("G-1"),
            Input::builder().chapter(Some(Json(json!(1)))).build(),
        )
        .await
        .unwrap();
        assert!(ch.text.contains(&reworded), "{}", ch.text);
        assert!(ch.text.contains("Match partner rollout scope"), "{}", ch.text);
    })
    .await;
}

#[tokio::test]
async fn long_goal_block_in_live_chapter_keeps_rounds_in_whole_outline() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        seed_rounds(&t, 2).await;
        let needs = "Vendor access ".repeat(260);
        let block = GoalBlock {
            on: t.sam.person_id().into(),
            needs: needs.clone(),
        };
        t.state
            .run_write(async |w| block_goal(w, &t.quill, at("G-1"), block).await)
            .await
            .unwrap();
        let whole = outline(&t.state, &t.ana, at("G-1"), Input::default())
            .await
            .unwrap();
        assert!(whole.text.chars().count() <= 8_000);
        assert!(whole.text.contains(&needs), "{}", whole.text);
        assert!(whole.text.contains("Launch round"), "{}", whole.text);
    })
    .await;
}

#[tokio::test]
async fn long_goal_block_in_closed_chapter_keeps_rounds_in_whole_outline() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        seed_rounds(&t, 2).await;
        let answer = "Vault token ".repeat(300);
        let resolved = GoalBlock {
            on: t.dana.person_id().into(),
            needs: "Short block".into(),
        };
        t.state
            .run_write(async |w| block_goal(w, &t.quill, at("G-1"), resolved).await)
            .await
            .unwrap();
        let reply = GoalAnswer {
            request: None,
            answer: answer.clone(),
            quote: None,
        };
        t.state
            .run_write(async |w| answer_goal(w, &t.dana, at("G-1"), reply).await)
            .await
            .unwrap();
        let needs = "Vendor access ".repeat(260);
        let waiting = GoalBlock {
            on: t.sam.person_id().into(),
            needs: needs.clone(),
        };
        t.state
            .run_write(async |w| block_goal(w, &t.quill, at("G-1"), waiting).await)
            .await
            .unwrap();
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let whole = outline(&t.state, &t.ana, at("G-1"), Input::default())
            .await
            .unwrap();
        assert!(whole.text.contains("Launch round"), "{}", whole.text);
        assert!(
            whole.text.contains("still waiting when the chapter closed"),
            "{}",
            whole.text
        );
        assert!(whole.text.contains(&needs), "{}", whole.text);
        assert!(!whole.text.contains(&answer), "{}", whole.text);
        let selector = Input::builder().chapter(Some(Json(json!(1)))).build();
        let ch = outline(&t.state, &t.ana, at("G-1"), selector.clone())
            .await
            .unwrap();
        let ch_text = read_all_parts(&t, &t.ana, selector, &ch).await;
        assert!(ch_text.contains(&needs) && ch_text.contains(&answer));
    })
    .await;
}

#[tokio::test]
async fn ownership_offer_keeps_ask_in_outline_and_selected_chapter() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let offer = lorebay_core::GoalOffer {
            to: t.ana.person_id().into(),
            quote: None,
        };
        let goal = t
            .state
            .run_write(async |w| lorebay_core::offer_goal(w, &f.person, at("G-1"), offer).await)
            .await
            .unwrap();
        let request = goal
            .waiting
            .iter()
            .map(RequestReadExt::expect_full)
            .find(|r| r.kind == "ownership")
            .unwrap();
        let request =
            lorebay_core::read_person_request(&t.state, &t.ana, SPACE, &request.request.key)
                .await
                .unwrap();
        let request = serde_json::to_value(request).unwrap();
        let ask = request["words"]["ask"].as_str().unwrap();
        for selector in [
            Input::default(),
            Input::builder().chapter(Some(Json(json!(1)))).build(),
        ] {
            let first = outline(&t.state, &t.ana, at("G-1"), selector.clone())
                .await
                .unwrap();
            let text = read_all_parts(&t, &t.ana, selector, &first).await;
            assert!(text.contains(ask), "Missing {ask}: {text}");
        }
    })
    .await;
}

#[tokio::test]
async fn text_arguments_refuse_unknown_records_and_unpinned_parts() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        for (field, input) in [
            ("chapter", Input { chapter: Some(Json(json!(99))), ..Input::default() }),
            ("round", Input { round: Some(Json(json!(99))), ..Input::default() }),
            ("round", Input { chapter: Some(Json(json!(1))), round: Some(Json(json!(1))), ..Input::default() }),
            ("order", Input { order: Some(Text("other".into())), ..Input::default() }),
            ("revision", Input { part: Some(Json(json!(2))), ..Input::default() }),
            ("part", Input { part: Some(Json(json!(0))), ..Input::default() }),
        ] {
            assert!(matches!(outline(&t.state, &t.sam, at("G-1"), input).await, Err(GoalError::Validation { field: actual, .. }) if actual == field), "{field}");
        }
    }).await;
}

#[tokio::test]
async fn waiting_suggestions_appear_whole_and_none_wait_note_follows_requests() {
    databases(async |f| {
        let mut t = team(f).await;
        t.state = f.state_with(Gates {
            surfaces: vec![SUGGESTIONS_SURFACE],
            clock: Some(t.clock.clone()),
            ..Gates::default()
        });
        start(f, &t, vec![pass_fail("Ready")]).await;
        record_agent_call(&t.state, &t.quill).await.unwrap();
        assert_waiting_goal_suggestion(&t).await;
        assert_parted_goal_requests_without_suggestions(&t).await;
    })
    .await;
}

async fn assert_waiting_goal_suggestion(t: &super::findings::Team) {
    let empty = outline(&t.state, &t.quill, at("G-1"), Input::default())
        .await
        .unwrap();
    assert!(
        empty.text.contains("No suggestions wait."),
        "{}",
        empty.text
    );
    assert!(!empty.text.contains("Waiting on people:"), "{}", empty.text);

    let anchor = SuggestionAnchorInput::builder().record("G-1").build();
    let sent = t
        .state
        .run_write(async |w| {
            suggest_goal(
                w,
                &t.ana,
                at("G-1"),
                SuggestTaskInput::builder()
                    .words("Check vendor SLA")
                    .on(vec![anchor])
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let ana_view = outline(&t.state, &t.ana, at("G-1"), Input::default())
        .await
        .unwrap();
    let quill_view = outline(&t.state, &t.quill, at("G-1"), Input::default())
        .await
        .unwrap();
    assert_eq!(ana_view.revision, quill_view.revision);
    assert_eq!(quill_view.text.replace(" (you)", ""), ana_view.text);
    for needle in [
        "Waiting on people:",
        "Suggestion S-1 from ana, waiting for sam's Quill:",
        "Check vendor SLA",
        "G-1 · selected at rev 1",
    ] {
        assert!(
            ana_view.text.contains(needle),
            "missing {needle}: {}",
            ana_view.text
        );
    }
    assert!(
        !ana_view.text.contains("No suggestions wait."),
        "{}",
        ana_view.text
    );
    decline_and_recheck_goal_suggestion(t, &sent.id).await;
}

async fn decline_and_recheck_goal_suggestion(t: &super::findings::Team, id: &str) {
    deliver_ordinary_arrivals(&t.state, &t.quill).await.unwrap();
    t.state
        .run_write(async |w| {
            decline_suggestion(
                w,
                &t.quill,
                SuggestionTarget::builder()
                    .path_space(Some(SPACE))
                    .suggestion_id(id)
                    .build(),
                DeclineSuggestionInput::builder()
                    .reason("Already covered")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let after_decline = outline(&t.state, &t.ana, at("G-1"), Input::default())
        .await
        .unwrap();
    assert!(
        after_decline.text.contains("No suggestions wait."),
        "{}",
        after_decline.text
    );
    assert!(
        !after_decline.text.contains("Check vendor SLA"),
        "{}",
        after_decline.text
    );
}

async fn assert_parted_goal_requests_without_suggestions(t: &super::findings::Team) {
    let parent = goal_parent(&t.state, &t.quill, "Parted goal requests").await;
    for n in 0..5 {
        let question: AskQuestion = serde_json::from_value(json!({"to":t.sam.person_id(), "task_id":parent.task_id.expose(), "question":format!("Region {n}? {}", "\u{754c}".repeat(1_980))})).unwrap();
        t.state
            .run_write(async |w| ask_question(w, &t.quill, SPACE, question).await)
            .await
            .unwrap();
    }
    let p1 = outline(&t.state, &t.sam, at("G-1"), Input::default())
        .await
        .unwrap();
    assert_eq!(p1.parts, 2);
    assert!(p1.text.contains("No suggestions wait."), "{}", p1.text);
    let p2 = outline(
        &t.state,
        &t.sam,
        at("G-1"),
        Input::builder()
            .part(Some(Json(json!(2))))
            .revision(Some(Text(p1.revision)))
            .build(),
    )
    .await
    .unwrap();
    assert!(!p2.text.contains("No suggestions wait."), "{}", p2.text);
}
