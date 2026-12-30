use std::sync::Arc;

use futures_util::future::BoxFuture;
use sea_orm::DatabaseTransaction;

use lorebay_core::PageArgument::{Json, Text};
use lorebay_core::{
    ActorChannel, AgentFileName, AgentFileSummary, AllowAll, Allowance, AskQuestion, CallContext,
    CallTarget, Caller, CallerPolicy, CancelTaskInput, CreatedTask, DisplayNameChange, FileAt,
    GoalAccept, GoalAnswer, GoalBlock, GoalChanges, GoalDecline, GoalError, GoalHealthValue,
    GoalOffer, GoalOutlineContent as Content, GoalOutlineInput as Input, GoalOutlineTextInput,
    KnowledgeChanges, KnowledgeTarget, LibraryState, NewAgentFile, NewAgentFileStore,
    NewKnowledgeEntry, NewPlanItem, NewPlanRevision, NewRoundFinding, NewRoundUsed, NewTask,
    NotePassageInput, OpenNoteInput, PersonRequestContent, PersonRequestSource,
    PersonRequestStatus, PersonRequestTarget, RequestAnswer, ResultSection, StorePart, StoreReport,
    TaskCancelCode, TaskCancelReason, TaskChanges, TaskEnding, TaskFinishInput, TaskFlagKind,
    TaskGoalChange, TaskReason, TaskResultDraft, TaskResultInput, TaskState, TaskTitle,
    VersionedKnowledgeTarget, accept_goal, answer_goal, answer_request, ask_question, block_goal,
    cancel_task, change_goal, change_knowledge_entry, change_task, claim_task, decline_goal,
    finish_task, get_goal_outline as outline, not_me_request, offer_goal, plan_task,
    put_agent_file_part, read_goal_outline_text as text_outline, read_person_request,
    renew_task_claim, reopen_goal, report_agent_file, start_agent_file_store,
    submit_person_request,
};
use serde_json::json;

use super::databases;
use super::findings::{pass, pass_fail, record, start, team};
use super::health::tick;
use super::plans::revise;
use super::pursuit::{at, drop_key};
use super::rounds::{
    claim_and_finish_task, finish_planned_task, goal_parent, round_input, send_round,
};
use super::updates::{report, send};
use crate::agent_file_stores::support::body;
use crate::declined_duplicates::RefuseReadTarget;
use crate::helpers::{Fixture, Gates, RefuseRead, SPACE, target, title};
use crate::knowledge::create as create_entry;
use crate::person_requests::backdate;
use crate::person_requests::relays::relay_state;
use crate::wait_for_outline;

#[tokio::test]
async fn outline_changes_refresh_pending_counts_when_another_request_is_answered() {
    for answered in [0, 4] {
        databases(async |f| {
            let t = team(f).await;
            start(f, &t, vec![pass_fail("Ready")]).await;
            let task = goal_parent(&t.state, &t.quill, "Choose launch region").await;
            let empty = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
            let mut requests = Vec::new();
            for index in 0..6 {
                let question = AskQuestion::builder()
                    .to(t.sam.person_id())
                    .question(format!("Which launch region for shipment {}?", index + 1))
                    .task_id((index >= 4).then(|| task.task_id.clone()))
                    .build();
                let request = t.state.run_write(async |w| ask_question(w, &t.quill, SPACE, question).await).await.unwrap().request;
                requests.push(request.details.id);
            }
            let before = wait_for_outline("pending questions in goal outline", async || {
                let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(empty.revision.clone()))).build()).await.unwrap();
                page.objects.iter().any(|o| matches!(&o.content,
                    Content::Request(r) if r.details.id == requests[5] && r.details.agent_open_count == Some(6)))
                    .then_some(page)
            }).await;
            let answer = RequestAnswer::builder().text(Some("Start with Europe".into())).build();
            t.state.run_write(async |w| answer_request(w, &t.sam, SPACE, &requests[answered], answer).await).await.unwrap();
            let delta = wait_for_outline("refreshed pending request count in goal outline", async || {
                let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(before.revision.clone()))).build()).await.unwrap();
                page.objects.iter().any(|o| matches!(&o.content,
                    Content::Request(r) if r.details.id == requests[5] && r.details.agent_open_count.is_none()))
                    .then_some(page)
            }).await;
            let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
            for object in full.objects.iter().filter(|o| matches!(&o.content,
                Content::Request(r) if r.details.status == PersonRequestStatus::Pending)) {
                let changed = delta.objects.iter().find(|o| o.id == object.id).unwrap();
                assert_eq!(format!("{:?}", changed.content), format!("{:?}", object.content));
            }
        }).await;
    }
}

#[tokio::test]
async fn outline_uses_expired_answer_and_not_me_state_before_settlement() {
    for reopen in [false, true] {
        expired_request_outline(reopen).await;
    }
}

async fn expired_request_outline(reopen: bool) {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let (state, relay) = relay_state(f, Gates { clock: Some(t.clock.clone()), ..Gates::default() });
        let relay = Caller { agent_sign_in_id: relay.agent_sign_in_id, channel: relay.channel, ..t.quill.clone() };
        let task = goal_parent(&t.state, &t.quill, "Choose launch region").await;
        let web = Caller { channel: Some(ActorChannel::Web), ..t.sam.clone() };
        let question = serde_json::from_value(json!({
            "to": web.person_id(), "question": "Which region?", "task_id": task.task_id.expose(),
            "wait": true, "options": [{"label": "Europe"}, {"label": "Asia"}]
        })).unwrap();
        let request = t.state.run_write(async |w| ask_question(w, &t.quill, SPACE, question).await).await.unwrap().request;
        let words = serde_json::to_value(request.details.words.as_ref().unwrap()).unwrap();
        let answer = RequestAnswer::builder()
            .option(Some(words["options"][0]["id"].as_str().unwrap().into()))
            .hold((!reopen).then_some(true))
            .quote(reopen.then(|| "Start in Europe".into())).build();
        let actor = if reopen { &relay } else { &web };
        state.run_write(async |w| answer_request(w, actor, SPACE, &request.details.id, answer).await).await.unwrap();
        if reopen {
            let answered = read_person_request(&t.state, &web, SPACE, &request.details.id).await.unwrap();
            let decision = answered.details.resolution.unwrap().not_me.unwrap().decision;
            let input = serde_json::from_value(json!({"decision": decision, "hold": true})).unwrap();
            t.state.run_write(async |w| not_me_request(w, &web, PersonRequestTarget::Id(&request.details.id), input).await).await.unwrap();
        }
        let before = outline(&t.state, &web, at("G-1"), Input::builder().build()).await.unwrap();
        let deadline = backdate(f, &request.details.id).await.unwrap();
        for since in [None, Some(Text(before.revision.clone()))] {
            let page = outline(&t.state, &web, at("G-1"), Input::builder().since(since.clone()).build()).await;
            if reopen && since.is_some() {
                assert!(matches!(page.unwrap_err(), GoalError::Validation { field, .. } if field == "since"));
                continue;
            }
            let page = page.unwrap();
            assert_eq!(page.header.unwrap().requests.len(), usize::from(reopen));
            let outcome = page.objects.iter().find_map(|o| match &o.content {
                Content::Outcome(r) if r.details.id == request.details.id => Some(r),
                _ => None,
            });
            assert_eq!(outcome.is_none(), reopen);
            if let Some(outcome) = outcome {
                assert_eq!(outcome.decided_at, Some(deadline.timestamp_millis()));
            }
            let summary = page.objects.iter().find_map(|o| match &o.content {
                Content::Task(summary) if summary.task_id.expose() == task.task_id.expose() => Some(summary),
                _ => None,
            }).unwrap();
            assert_eq!(summary.state, if reopen { TaskState::Waiting } else { TaskState::Working });
            let question = page.objects.iter().find_map(|o| match &o.content {
                Content::Request(r) if r.details.id == request.details.id => Some(r),
                _ => None,
            }).unwrap();
            assert_eq!(question.details.status, if reopen { PersonRequestStatus::Pending } else { PersonRequestStatus::Resolved });
        }
    }).await;
}

#[tokio::test]
async fn outline_hides_block_words_when_request_read_is_refused() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        for on in [&t.sam, &t.dana] {
            let block = GoalBlock { on: on.person_id().into(), needs: "Vendor login".into() };
            t.state.run_write(async |w| block_goal(w, &t.quill, at("G-1"), block).await).await.unwrap();
        }
        let denied = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            caller_policy: Some(Arc::new(RefuseRead { operation: "get_request", space_id: None })),
            ..Gates::default()
        });
        for elapsed in [0, 14 * 24 * 3600] {
            t.clock.advance(elapsed);
            tick(&t.state).await;
            let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
            assert!(format!("{full:?}").contains("Vendor login"));
            if elapsed > 0 {
                assert!(full.header.as_ref().unwrap().goal.goal.health.history.iter().any(|p| p.health == Some(GoalHealthValue::BlockedGoal)));
            }
            let hidden = outline(&denied, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
            assert!(!format!("{hidden:?}").contains("Vendor login"), "{hidden:?}");
            for (state, visible) in [(&t.state, true), (&denied, false)] {
                let text = text_outline(state, &t.sam, at("G-1"), GoalOutlineTextInput::default()).await.unwrap();
                assert_eq!(text.text.contains("Vendor login"), visible, "{}", text.text);
            }
            assert!(!full.objects.iter().any(|o| matches!(&o.content, Content::Event(e) if matches!(e.kind.as_str(), "blocked" | "unblocked"))));
        }
        let answer = GoalAnswer { request: None, answer: "Use the team vault".into(), quote: None };
        t.state.run_write(async |w| answer_goal(w, &t.sam, at("G-1"), answer).await).await.unwrap();
        let hidden = outline(&denied, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
        let hidden = format!("{hidden:?}");
        assert!(!hidden.contains("Vendor login") && !hidden.contains("Use the team vault"), "{hidden}");
        let before = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
        let offer = GoalOffer { to: t.dana.person_id().into(), quote: None };
        t.state.run_write(async |w| offer_goal(w, &f.person, at("G-1"), offer.clone()).await).await.unwrap();
        let offered = wait_for_outline("offered request in outline", async || {
            let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(before.revision.clone()))).build()).await.unwrap();
            page.objects.iter().any(|o| matches!(&o.content, Content::Request(_))).then_some(page)
        }).await;
        let decline = GoalDecline {
            from_step_up_page: false, request: None, version: None,
            reason: "Capacity this week".into(), quote: None,
        };
        t.state.run_write(async |w| decline_goal(w, &t.dana, at("G-1"), decline).await).await.unwrap();
        wait_for_outline("declined offer outcome in outline", async || {
            let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(offered.revision.clone()))).build()).await.unwrap();
            page.objects.iter().any(|o| matches!(&o.content, Content::Outcome(_))).then_some(())
        }).await;
        t.state.run_write(async |w| offer_goal(w, &f.person, at("G-1"), offer).await).await.unwrap();
        let accept = GoalAccept { request: None, quote: None };
        t.state.run_write(async |w| accept_goal(w, &t.dana, at("G-1"), accept).await).await.unwrap();
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
        assert!(!full.objects.iter().any(|o| matches!(&o.content, Content::Event(e) if matches!(e.kind.as_str(), "offered" | "offer_declined" | "owner_changed"))));
        let hidden = format!("{:?}", outline(&denied, &t.sam, at("G-1"), Input::builder().build()).await.unwrap());
        assert!(!hidden.contains("offered ownership") && !hidden.contains("declined ownership") && !hidden.contains("took over from"), "{hidden}");
    }).await;
}

#[tokio::test]
async fn outline_groups_typed_records_with_header_and_chapters() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        send_round(&t.state, &t.quill, "G-1", round_input("Draft"))
            .await
            .unwrap();
        let item = NewPlanItem {
            title: Some("Draft email".into()),
            brief: Some("Draft the launch email".into()),
            ..NewPlanItem::default()
        };
        let plan = NewPlanRevision::builder()
            .base(0)
            .reason("Adjust delivery")
            .items(vec![item])
            .build();
        revise(&t.state, &t.quill, "G-1", plan).await.unwrap();
        record(&t, &t.dana, "C-1", pass()).await;
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let input = Input::builder().limit(Some(Json(json!(100)))).build();
        let page = outline(&t.state, &f.person, at("G-1"), input)
            .await
            .unwrap();
        assert_eq!(page.chapters.len(), 2);
        assert!(!page.chapters[0].heading.dates.is_empty());
        assert!(page.header.unwrap().plan.is_some());
        let kinds = page
            .objects
            .iter()
            .map(|o| match &o.content {
                Content::Round(_) => "round",
                Content::Finding(_) => "finding",
                Content::PlanRevision { .. } => "plan_revision",
                Content::Update { .. } => "update",
                Content::Event(e) => e.kind.as_str(),
                Content::Task(_) => "task",
                _ => "other",
            })
            .collect::<Vec<_>>();
        for kind in [
            "round",
            "finding",
            "plan_revision",
            "update",
            "terms_version",
        ] {
            assert!(kinds.contains(&kind), "{kind}");
        }
        assert!(kinds.contains(&"request") && kinds.contains(&"task"));
    })
    .await;
}

#[tokio::test]
async fn outline_newest_reverses_chapters_and_rounds() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        send_round(&t.state, &t.quill, "G-1", round_input("First"))
            .await
            .unwrap();
        t.clock.advance(1);
        send_round(&t.state, &t.quill, "G-1", round_input("Second"))
            .await
            .unwrap();
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        send_round(&t.state, &t.quill, "G-1", round_input("Next chapter"))
            .await
            .unwrap();
        let input = Input::builder().order(Some(Text("newest".into()))).build();
        let page = outline(&t.state, &f.person, at("G-1"), input)
            .await
            .unwrap();
        assert_eq!(
            page.chapters
                .iter()
                .map(|c| c.heading.number)
                .collect::<Vec<_>>(),
            vec![2, 1]
        );
        let rounds = page
            .objects
            .iter()
            .filter_map(|o| match &o.content {
                Content::Round(r) => Some(r.number),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(rounds, vec![3, 2, 1]);
    })
    .await;
}

#[tokio::test]
async fn outline_freezes_closed_counts_and_checks_after_canceling_planned_tasks() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
        super::tasks::try_plan(
            &t.state,
            (&t.quill, SPACE),
            parent.task_id.expose(),
            "Planned work",
            None,
        )
        .await
        .unwrap();
        record(&t, &t.dana, "C-1", pass()).await;
        send(&t.state, &t.quill, report(GoalHealthValue::OnTrack))
            .await
            .unwrap();
        let input = Input::builder().chapter(Some(Json(json!(1)))).build();
        let before = outline(&t.state, &f.person, at("G-1"), input.clone())
            .await
            .unwrap();
        assert_eq!(before.chapters[0].checks[0].state, "passed");
        assert_eq!(before.chapters[0].tasks.open, 2);
        drop_key(&t.state, &f.person, "G-1").await;
        let canceled = wait_for_outline("the canceled planned task", async || {
            let delta = outline(
                &t.state,
                &f.person,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(before.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            delta.objects.into_iter().find(|o| {
                matches!(&o.content,
                Content::Task(task) if task.state == TaskState::Canceled)
            })
        })
        .await;
        assert_eq!(canceled.chapter, 2);
        let after = outline(&t.state, &f.person, at("G-1"), input)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&before.chapters).unwrap(),
            serde_json::to_value(&after.chapters).unwrap()
        );
        assert_eq!(
            format!("{:?}", before.objects),
            format!("{:?}", after.objects)
        );
        let input = Input::builder().order(Some(Text("newest".into()))).build();
        let ended = outline(&t.state, &f.person, at("G-1"), input)
            .await
            .unwrap();
        assert_eq!(ended.chapters[0].tasks.open, 1);
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_live_tasks_when_goal_is_reopened() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Keep working").await;
        drop_key(&t.state, &f.person, "G-1").await;
        let before = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        t.state
            .run_write(async |w| reopen_goal(w, &f.person, SPACE, "G-1").await)
            .await
            .unwrap();
        let delta = wait_for_outline("reopening in goal outline", async || {
            let page = outline(
                &t.state,
                &f.person,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(before.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            page.objects
                .iter()
                .any(|o| {
                    matches!(&o.content,
                Content::Event(e) if e.kind == "reopened")
                })
                .then_some(page)
        })
        .await;
        let full = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let live = full.chapters.last().unwrap();
        assert_eq!(live.tasks.open, 1);
        let summary = full
            .objects
            .iter()
            .find(|o| {
                matches!(&o.content,
            Content::Task(t) if t.task_id.expose() == task.task_id.expose())
            })
            .unwrap();
        assert_eq!(summary.chapter, live.heading.number);
        assert!(delta.objects.iter().any(|o| o.id == summary.id
            && o.chapter == summary.chapter
            && format!("{:?}", o.content) == format!("{:?}", summary.content)));
    })
    .await;
}

#[tokio::test]
async fn outline_changes_include_round_finding_used_result_and_answer() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
        let task = finish_planned_task(&t.state, &t.quill, &parent, "Draft email").await;
        let question: AskQuestion = serde_json::from_value(json!({"to": t.sam.person_id(), "question":"Which region?", "task_id":parent.task_id.expose()})).unwrap();
        let request = t.state.run_write(async |w| ask_question(w, &t.quill, SPACE, question).await).await.unwrap().request;
        t.clock.advance(1);
        let before = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
        let block = GoalBlock { on: t.sam.person_id().into(), needs: "Vendor login".into() };
        t.state.run_write(async |w| block_goal(w, &t.quill, at("G-1"), block).await).await.unwrap();
        let blocked = wait_for_outline("blocked request in outline", async || {
            let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(before.revision.clone()))).build()).await.unwrap();
            page.objects.iter().any(|o| matches!(o.content, Content::Request(_))).then_some(page)
        }).await;
        assert!(blocked.objects.iter().all(|o| matches!(o.content, Content::Request(_))));
        let answer = GoalAnswer { request: None, answer: "Use the team vault".into(), quote: None };
        t.state.run_write(async |w| answer_goal(w, &t.sam, at("G-1"), answer).await).await.unwrap();
        wait_for_outline("answered block outcome in outline", async || {
            let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(blocked.revision.clone()))).build()).await.unwrap();
            page.objects.iter().any(|o| matches!(&o.content, Content::Outcome(_))).then_some(())
        }).await;
        let answer = RequestAnswer::builder().text(Some("Start with Europe".into())).build();
        t.state.run_write(async |w| answer_request(w, &t.sam, SPACE, &request.details.id, answer).await).await.unwrap();
        let mut round = round_input("Used the draft");
        round.findings = vec![NewRoundFinding { check: "C-1".into(), finding: pass() }];
        round.used = vec![NewRoundUsed { task: task.key, version: 1 }];
        send_round(&t.state, &t.quill, "G-1", round).await.unwrap();
        let delta = wait_for_outline("round, finding, used result, and outcome", async || {
            let page = outline(&t.state, &t.sam, at("G-1"), Input::builder().since(Some(Text(before.revision.clone()))).build()).await.unwrap();
            (page.objects.iter().any(|o| matches!(o.content, Content::Round(_)))
                && page.objects.iter().any(|o| matches!(o.content, Content::Finding(_)))
                && page.objects.iter().any(|o| matches!(o.content, Content::Result { used_at: Some(_), .. }))
                && page.objects.iter().any(|o| matches!(o.content, Content::Outcome(_))))
            .then_some(page)
        }).await;
        assert!(!delta.objects.iter().any(|o| matches!(o.content, Content::Event(_))));
    }).await;
}

#[tokio::test]
async fn outline_changes_return_only_pursuit_end_at_same_timestamp() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let before = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
        super::pursuit::release(&t.state, &t.quill, "G-1", "Handing over").await.unwrap();
        let delta = wait_for_outline("pursuit_ended event in outline", async || {
            let input = Input::builder().since(Some(Text(before.revision.clone()))).build();
            let page = outline(&t.state, &t.sam, at("G-1"), input).await.unwrap();
            (!page.objects.is_empty()).then_some(page)
        })
        .await;
        assert_eq!(delta.objects.len(),1);
        assert!(matches!(&delta.objects[0].content,Content::Event(event) if event.kind == "pursuit_ended"));
        assert!(delta.header.unwrap().goal.goal.pursuer.is_none());
    }).await;
}

#[tokio::test]
async fn outline_changes_refresh_records_when_chapter_closes() {
    for missed in [false, true] {
        databases(async |f| {
            let t = team(f).await;
            start(f, &t, vec![pass_fail("Ready")]).await;
            let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
            finish_planned_task(&t.state, &t.quill, &parent, "Draft email").await;
            let question: AskQuestion = serde_json::from_value(json!({
                "to": t.sam.person_id(), "question": "Which region?", "task_id": parent.task_id.expose()
            })).unwrap();
            t.state.run_write(async |w| ask_question(w, &t.quill, SPACE, question).await).await.unwrap();
            let before = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
            assert!(before.objects.iter().any(|o| matches!(o.content, Content::Request(_))));
            assert!(before.objects.iter().any(|o| matches!(o.content, Content::Result { .. })));
            if missed {
                t.clock.advance(9 * 24 * 3600);
                send_round(&t.state, &t.quill, "G-1", round_input("After grace")).await.unwrap();
                tick(&t.state).await;
            } else {
                send(&t.state, &t.quill, report(GoalHealthValue::OnTrack)).await.unwrap();
            }
            let delta = wait_for_outline("closed chapter records in outline", async || {
                let page = outline(
                    &t.state, &t.sam, at("G-1"),
                    Input::builder().since(Some(Text(before.revision.clone()))).build(),
                ).await.unwrap();
                (page.chapters.len() == 2
                    && (!missed || page.objects.iter().any(|o| o.chapter == 2 && matches!(o.content, Content::Round(_)))))
                .then_some(page)
            }).await;
            assert_eq!(delta.chapters.iter().map(|c| c.heading.number).collect::<Vec<_>>(), vec![1, 2]);
            let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build()).await.unwrap();
            for object in full.objects.iter().filter(|o| o.chapter == 1) {
                assert!(delta.objects.iter().any(|o| format!("{o:?}") == format!("{object:?}")), "missing {object:?}");
            }
            if missed {
                assert!(delta.objects.iter().any(|o| o.chapter == 2 && matches!(o.content, Content::Round(_))));
            }
        }).await;
    }
}

#[tokio::test]
async fn outline_cursor_keeps_first_revision_while_round_is_added() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        send_round(&t.state, &t.quill, "G-1", round_input("First"))
            .await
            .unwrap();
        let first = outline(
            &t.state,
            &t.sam,
            at("G-1"),
            Input::builder().limit(Some(Json(json!(1)))).build(),
        )
        .await
        .unwrap();
        send_round(&t.state, &t.quill, "G-1", round_input("Second"))
            .await
            .unwrap();
        let next = outline(
            &t.state,
            &t.sam,
            at("G-1"),
            Input::builder().cursor(first.next_cursor.map(Text)).build(),
        )
        .await
        .unwrap();
        assert_eq!(first.revision, next.revision);
    })
    .await;
}

#[tokio::test]
async fn outline_refuses_invalid_arguments_after_goal_access() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        for input in [
            Input::builder()
                .since(Some(Text("invalid".into())))
                .chapter(Some(Json(json!(1))))
                .build(),
            Input::builder().order(Some(Text("random".into()))).build(),
            Input::builder().chapter(Some(Json(json!(42)))).build(),
        ] {
            let hidden = outline(&t.state, &t.sam, at("G-404"), input.clone())
                .await
                .unwrap_err();
            assert!(matches!(hidden, GoalError::NotFound));
            let error = outline(&t.state, &t.sam, at("G-1"), input)
                .await
                .unwrap_err();
            assert!(matches!(error, GoalError::Validation { .. }));
        }
    })
    .await;
}

async fn await_goal_reset(state: &LibraryState, caller: &Caller, goal: &str, revision: &str) {
    wait_for_outline("since reset after task goal change", async || {
        let delta = outline(
            state,
            caller,
            at(goal),
            Input::builder()
                .since(Some(Text(revision.to_owned())))
                .build(),
        )
        .await;
        assert!(
            delta.is_ok()
                || matches!(&delta, Err(GoalError::Validation { field, .. }) if field == "since"),
            "{delta:?}"
        );
        delta.is_err().then_some(())
    })
    .await;
}

#[tokio::test]
async fn outline_changes_require_a_full_read_when_a_task_changes_goal() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        super::set(f, &f.person, SPACE, super::input())
            .await
            .unwrap();
        let task = goal_parent(&t.state, &t.quill, "Filed task").await;
        for (change, affected) in [
            (TaskGoalChange::Under("G-2".into()), vec!["G-1", "G-2"]),
            (TaskGoalChange::Unfiled, vec!["G-2"]),
            (TaskGoalChange::Under("G-1".into()), vec!["G-1"]),
        ] {
            let mut revisions = Vec::new();
            for goal in ["G-1", "G-2"] {
                let before = outline(&t.state, &f.person, at(goal), Input::builder().build())
                    .await
                    .unwrap();
                revisions.push((goal, before.revision));
            }
            let changes = TaskChanges::builder().goal(change).build();
            t.state
                .run_write(async |w| change_task(w, &f.person, target(&task), changes).await)
                .await
                .unwrap();
            for (goal, revision) in revisions.iter().filter(|(goal, _)| affected.contains(goal)) {
                await_goal_reset(&t.state, &f.person, goal, revision).await;
            }
            for (goal, revision) in revisions
                .iter()
                .filter(|(goal, _)| !affected.contains(goal))
            {
                let delta = outline(
                    &t.state,
                    &f.person,
                    at(goal),
                    Input::builder().since(Some(Text(revision.clone()))).build(),
                )
                .await;
                assert!(delta.is_ok(), "{delta:?}");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn outline_changes_return_a_task_that_was_canceled() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Launch parent").await;
        let before = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let cancel = CancelTaskInput::builder()
            .reason(TaskCancelReason::Agent {
                code: TaskCancelCode::NotNeeded,
                words: TaskReason::try_from("No longer needed".to_owned()).unwrap(),
                of: None,
            })
            .build();
        t.state
            .run_write(async |w| cancel_task(w, &t.quill, target(&task), cancel).await)
            .await
            .unwrap();
        let delta = wait_for_outline("canceled task in outline", async || {
            let page = outline(
                &t.state,
                &f.person,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(before.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            page.objects
                .iter()
                .any(|o| matches!(&o.content, Content::Task(summary)
                if summary.task_id.expose() == task.task_id.expose() && summary.state == TaskState::Canceled))
                .then_some(page)
        })
        .await;
        assert!(
            delta
                .objects
                .iter()
                .any(|o| matches!(&o.content, Content::Task(summary)
                if summary.task_id.expose() == task.task_id.expose() && summary.state == TaskState::Canceled))
        );
        let full = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        assert!(!full.objects.iter().any(
            |o| matches!(&o.content, Content::Task(summary) if summary.task_id.expose() == task.task_id.expose())
        ));
    })
    .await;
}

#[tokio::test]
async fn outline_keeps_missed_chapter_task_counts_at_boundary() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Launch parent").await;
        finish_planned_task(&t.state, &t.quill, &parent, "Draft email").await;
        let first = super::tasks::try_plan(
            &t.state,
            (&t.quill, SPACE),
            parent.task_id.expose(),
            "First child",
            None,
        )
        .await
        .unwrap();
        let second = super::tasks::try_plan(
            &t.state,
            (&t.quill, SPACE),
            parent.task_id.expose(),
            "Second child",
            None,
        )
        .await
        .unwrap();
        t.clock.advance(9 * 24 * 3600);
        claim_and_finish_task(&t.state, &t.quill, &first, "First child").await;
        t.state
            .run_write(async |w| claim_task(w, &t.quill, target(&second)).await)
            .await
            .unwrap();
        let refile = TaskChanges::builder().goal(TaskGoalChange::Unfiled).build();
        t.state
            .run_write(async |w| change_task(w, &t.quill, target(&second), refile).await)
            .await
            .unwrap();
        goal_parent(&t.state, &t.quill, "Late task").await;
        tick(&t.state).await;
        let input = Input::builder().chapter(Some(Json(json!(1)))).build();
        let chapter = outline(&t.state, &f.person, at("G-1"), input)
            .await
            .unwrap();
        assert_eq!(chapter.chapters[0].tasks.done, 1);
        assert_eq!(chapter.chapters[0].tasks.failed, 0);
        assert_eq!(chapter.chapters[0].tasks.open, 3);
    })
    .await;
}

async fn upload_goal_file(
    f: &Fixture,
    (state, agent): (&LibraryState, &Caller),
    task: &CreatedTask,
) -> String {
    let content = b"a\nb\nc\n";
    let store = NewAgentFileStore {
        file: NewAgentFile::builder()
            .file_name(AgentFileName::try_from("notes.md".to_owned()).unwrap())
            .summary(AgentFileSummary::try_from("Notes".to_owned()).unwrap())
            .build(),
        size: content.len() as u64,
    };
    let file = state
        .run_write(async |w| {
            start_agent_file_store(w, &f.streams, agent, target(task), store).await
        })
        .await
        .unwrap();
    let part = StorePart {
        at: FileAt {
            space: SPACE,
            file: &file.file_id,
        },
        store: &file.id,
        offset: 0,
    };
    put_agent_file_part(state, &f.streams, agent, part, body(content.to_vec()))
        .await
        .unwrap();
    report_agent_file(
        state,
        &f.streams,
        agent,
        StoreReport {
            at: None,
            store: &file.id,
            sent: content.len() as u64,
        },
    )
    .await
    .unwrap();
    file.key
}

async fn finish_with_file_note(
    f: &Fixture,
    (state, agent): (&LibraryState, &Caller),
    task: &CreatedTask,
) {
    let file_key = upload_goal_file(f, (state, agent), task).await;
    let passage = NotePassageInput::builder()
        .file(file_key)
        .version(1)
        .start(2)
        .end(2)
        .quote("b")
        .build();
    let note = OpenNoteInput::builder()
        .text("Quoted")
        .passage(Some(passage))
        .build();
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Done".to_owned()))
            .open(vec![note])
            .build(),
    )
    .unwrap();
    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(result))
        .build();
    state
        .run_write(async |w| finish_task(w, agent, target(task), finish).await)
        .await
        .unwrap();
}

#[tokio::test]
async fn outline_hides_proposals_when_linked_knowledge_read_is_refused() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Document launch").await;
        let content = PersonRequestContent::Create {
            entry: NewKnowledgeEntry::new(
                "Launch guide".into(),
                None,
                "Guide".into(),
                "Private launch instructions".into(),
            )
            .unwrap(),
            rationale: Some("Keep launch instructions".into()),
        };
        let source = PersonRequestSource::Task(target(&task));
        t.state
            .run_write(async |w| submit_person_request(w, &t.quill, source, content).await)
            .await
            .unwrap();
        let full = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let request = &full.header.as_ref().unwrap().requests[0];
        assert!(format!("{request:?}").contains("Private launch instructions"));
        let proposal = &request.details.proposals[0];
        let policies: Vec<Arc<dyn CallerPolicy>> = vec![
            Arc::new(RefuseReadTarget {
                operation: "get_knowledge",
                target: proposal.target.id.clone(),
                agent_only: false,
            }),
            Arc::new(RefuseReadTarget {
                operation: "get_request",
                target: proposal.id.clone(),
                agent_only: false,
            }),
            Arc::new(RefuseSpaceRead {
                operation: "get_knowledge",
            }),
        ];
        for (index, policy) in policies.into_iter().enumerate() {
            let denied = f.state_with(Gates {
                clock: Some(t.clock.clone()),
                caller_policy: Some(policy),
                ..Gates::default()
            });
            assert_hidden_goal_proposal(
                &denied,
                &f.person,
                &request.details.id,
                (index == 2).then_some(full.revision.as_str()),
            )
            .await;
        }
    })
    .await;
}

async fn assert_hidden_goal_proposal(
    state: &LibraryState,
    caller: &Caller,
    request: &str,
    since: Option<&str>,
) {
    let hidden = outline(state, caller, at("G-1"), Input::builder().build())
        .await
        .unwrap();
    assert!(!format!("{hidden:?}").contains("Private launch instructions"));
    assert!(
        !hidden
            .header
            .unwrap()
            .requests
            .iter()
            .any(|r| r.details.id == request)
    );
    assert!(!hidden.objects.iter().any(|o| matches!(&o.content,
        Content::Request(r) | Content::Outcome(r) if r.details.id == request)));
    if let Some(since) = since {
        let delta = outline(
            state,
            caller,
            at("G-1"),
            Input::builder().since(Some(Text(since.to_owned()))).build(),
        )
        .await;
        assert!(matches!(delta, Err(GoalError::Validation { field, .. }) if field == "since"));
    }
}

#[tokio::test]
async fn outline_hides_result_files_and_resets_since_when_file_read_is_refused() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "File task").await;
        finish_with_file_note(f, (&t.state, &t.quill), &task).await;
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let visible = full
            .objects
            .iter()
            .find_map(|o| match &o.content {
                Content::Result { result, .. } => Some(result),
                _ => None,
            })
            .unwrap();
        assert!(!visible.deliverables.is_empty());
        assert!(visible.open[0].passage.is_some());
        let denied = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_file",
                space_id: None,
            })),
            ..Gates::default()
        });
        let hidden = outline(&denied, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let redacted = hidden
            .objects
            .iter()
            .find_map(|o| match &o.content {
                Content::Result { result, .. } => Some(result),
                _ => None,
            })
            .unwrap();
        assert!(redacted.deliverables.is_empty());
        assert!(
            redacted
                .empty_sections
                .contains(&ResultSection::Deliverables)
        );
        assert!(redacted.open[0].passage.is_none());
        let reset = outline(
            &denied,
            &t.sam,
            at("G-1"),
            Input::builder().since(Some(Text(full.revision))).build(),
        )
        .await
        .unwrap_err();
        assert!(matches!(reset, GoalError::Validation { field, .. } if field == "since"));
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_task_goal_titles_when_goal_is_renamed() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Launch task").await;
        let before = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let changes = GoalChanges {
            version: 1,
            title: Some("Renamed goal".into()),
            ..GoalChanges::default()
        };
        t.state
            .run_write(async |w| change_goal(w, &f.person, SPACE, "G-1", changes).await)
            .await
            .unwrap();
        let delta = wait_for_outline("goal terms in outline", async || {
            let page = outline(
                &t.state,
                &t.sam,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(before.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            page.objects
                .iter()
                .any(|o| {
                    matches!(&o.content,
                Content::Event(e) if e.kind == "terms_version")
                })
                .then_some(page)
        })
        .await;
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let summary = |page: &lorebay_core::GoalOutline| {
            page.objects.iter().find_map(|o| match &o.content {
                Content::Task(s) if s.task_id.expose() == task.task_id.expose() => {
                    Some(serde_json::to_value(s).unwrap())
                }
                _ => None,
            })
        };
        let expected = summary(&full).unwrap();
        assert_eq!(expected["goal"]["title"], "Renamed goal");
        assert_eq!(summary(&delta), Some(expected));
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_task_requests_when_task_is_renamed() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Original task").await;
        let question: AskQuestion = serde_json::from_value(json!({
            "to": t.sam.person_id(), "question": "Which region?", "task_id": task.task_id.expose()
        }))
        .unwrap();
        let request = t
            .state
            .run_write(async |w| ask_question(w, &t.quill, SPACE, question).await)
            .await
            .unwrap()
            .request;
        let before = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let rename = TaskChanges::builder()
            .title(Some(
                TaskTitle::try_from("Renamed task".to_owned()).unwrap(),
            ))
            .build();
        t.state
            .run_write(async |w| change_task(w, &t.quill, target(&task), rename).await)
            .await
            .unwrap();
        let delta = wait_for_outline("renamed task in outline", async || {
            let page = outline(
                &t.state,
                &t.sam,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(before.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            page.objects
                .iter()
                .any(|o| matches!(&o.content, Content::Task(t) if t.title == "Renamed task"))
                .then_some(page)
        })
        .await;
        assert!(delta.objects.iter().any(|o| {
            matches!(
                &o.content,
                Content::Request(r)
                    if r.details.id == request.details.id
                        && r.details.target.as_ref().is_some_and(|t| t.title == "Renamed task")
            )
        }));
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_claim_when_lease_lapses_without_event() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let empty = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let task = goal_parent(&t.state, &t.quill, "Working task").await;
        let summary = |page: &lorebay_core::GoalOutline| {
            page.objects.iter().find_map(|o| match &o.content {
                Content::Task(s) if s.task_id.expose() == task.task_id.expose() => Some(s.clone()),
                _ => None,
            })
        };
        t.clock.advance(1);
        let before = wait_for_outline("working task indexed before claim lapses", async || {
            let page = outline(
                &t.state,
                &t.sam,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(empty.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            summary(&page).is_some().then_some(page)
        })
        .await;
        assert!(!summary(&before).unwrap().claim.as_ref().unwrap().lapsed);
        t.clock
            .advance(t.state.settings().core.tasks.claim_lease.as_secs());
        let delta = outline(
            &t.state,
            &t.sam,
            at("G-1"),
            Input::builder().since(Some(Text(before.revision))).build(),
        )
        .await
        .unwrap();
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let fresh = summary(&full).unwrap();
        assert!(fresh.claim.as_ref().unwrap().lapsed);
        assert!(
            fresh
                .flags
                .iter()
                .any(|f| f.kind == TaskFlagKind::ClaimLapsed)
        );
        assert_eq!(json!(summary(&delta)), json!(Some(fresh)));
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_claim_after_lease_only_renewal() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let empty = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let task = goal_parent(&t.state, &t.quill, "Working task").await;
        let claim = |page: &lorebay_core::GoalOutline| {
            page.objects.iter().find_map(|o| match &o.content {
                Content::Task(s) if s.task_id.expose() == task.task_id.expose() => s.claim.clone(),
                _ => None,
            })
        };
        let before = wait_for_outline("working task indexed in goal outline", async || {
            let page = outline(
                &t.state,
                &t.sam,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(empty.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            claim(&page).is_some().then_some(page)
        })
        .await;
        t.clock.advance(60);
        let renewed = t
            .state
            .run_write(async |w| renew_task_claim(w, &t.quill, target(&task)).await)
            .await
            .unwrap();
        assert!(renewed.renewed);
        let delta = outline(
            &t.state,
            &t.sam,
            at("G-1"),
            Input::builder()
                .since(Some(Text(before.revision.clone())))
                .build(),
        )
        .await
        .unwrap();
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let fresh = claim(&full).unwrap().lapses_at;
        assert!(fresh > claim(&before).unwrap().lapses_at);
        assert_eq!(claim(&delta).unwrap().lapses_at, fresh);
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_parent_when_child_is_planned() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let parent = goal_parent(&t.state, &t.quill, "Parent task").await;
        let before = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        t.clock.advance(60);
        let child = super::tasks::try_plan(
            &t.state,
            (&t.quill, SPACE),
            parent.task_id.expose(),
            "Planned child",
            None,
        )
        .await
        .unwrap();
        let delta = wait_for_outline("planned child in goal outline", async || {
            let page = outline(
                &t.state,
                &f.person,
                at("G-1"),
                Input::builder()
                    .since(Some(Text(before.revision.clone())))
                    .build(),
            )
            .await
            .unwrap();
            page.objects
                .iter()
                .any(|o| matches!(&o.content, Content::Task(s) if s.task_id.expose() == child.task_id.expose()))
                .then_some(page)
        })
        .await;
        let lapses = |page: &lorebay_core::GoalOutline| {
            page.objects
                .iter()
                .find_map(|o| match &o.content {
                    Content::Task(s) if s.task_id.expose() == parent.task_id.expose() => {
                        Some(s.claim.as_ref().unwrap().lapses_at)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let full = outline(&t.state, &f.person, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let fresh = lapses(&full);
        assert!(fresh > lapses(&before));
        assert_eq!(lapses(&delta), fresh);
    })
    .await;
}

#[derive(Clone, Debug, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RefuseSpaceRead {
    operation: &'static str,
}

impl CallerPolicy for RefuseSpaceRead {
    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        Box::pin(async move {
            if matches!(call.target, CallTarget::Space(_)) {
                RefuseRead {
                    operation: self.operation,
                    space_id: None,
                }
                .allow(tx, call)
                .await
            } else {
                AllowAll.allow(tx, call).await
            }
        })
    }
}

#[tokio::test]
async fn outline_hides_tasks_results_and_requests_when_space_task_read_is_refused() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Choose launch region").await;
        let question: AskQuestion = serde_json::from_value(json!({
            "to": t.sam.person_id(), "question": "Which region?", "task_id": task.task_id.expose(),
            "options": [{"label": "Europe"}, {"label": "Asia"}]
        }))
        .unwrap();
        t.state
            .run_write(async |w| ask_question(w, &t.quill, SPACE, question).await)
            .await
            .unwrap();
        finish_planned_task(&t.state, &t.quill, &task, "Draft email").await;
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        assert!(
            full.objects
                .iter()
                .any(|o| matches!(o.content, Content::Task(_)))
        );
        assert!(
            full.objects
                .iter()
                .any(|o| matches!(o.content, Content::Result { .. }))
        );
        assert!(
            full.objects
                .iter()
                .any(|o| matches!(o.content, Content::Request(_)))
        );
        let denied = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            caller_policy: Some(Arc::new(RefuseSpaceRead {
                operation: "get_task",
            })),
            ..Gates::default()
        });
        let hidden = outline(&denied, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        assert!(!hidden.objects.iter().any(|o| matches!(
            o.content,
            Content::Task(_) | Content::Result { .. } | Content::Request(_) | Content::Outcome(_)
        )));
        let header = hidden.header.unwrap();
        assert!(header.goal.work.results.is_empty());
        assert!(header.requests.is_empty());
        let reset = outline(
            &denied,
            &t.sam,
            at("G-1"),
            Input::builder().since(Some(Text(full.revision))).build(),
        )
        .await
        .unwrap_err();
        assert!(matches!(reset, GoalError::Validation { field, .. } if field == "since"));
    })
    .await;
}

#[tokio::test]
async fn outline_hides_summary_requests_when_space_request_read_is_refused() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Choose launch region").await;
        let denied = f.state_with(Gates {
            clock: Some(t.clock.clone()),
            caller_policy: Some(Arc::new(RefuseSpaceRead {
                operation: "get_request",
            })),
            ..Gates::default()
        });
        let before = outline(&denied, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        let question: AskQuestion = serde_json::from_value(json!({
            "to": t.sam.person_id(), "question": "Which region?",
            "task_id": task.task_id.expose(), "wait": true,
            "options": [{"label": "Europe"}, {"label": "Asia"}]
        }))
        .unwrap();
        t.state
            .run_write(async |w| ask_question(w, &t.quill, SPACE, question).await)
            .await
            .unwrap();
        let full = outline(&t.state, &t.sam, at("G-1"), Input::builder().build())
            .await
            .unwrap();
        assert!(full.objects.iter().any(|o| matches!(&o.content,
            Content::Task(t) if t.waiting_request.is_some())));
        for since in [None, Some(Text(before.revision.clone()))] {
            let summary = wait_for_outline("waiting task under request policy", async || {
                let page = outline(
                    &denied,
                    &t.sam,
                    at("G-1"),
                    Input::builder().since(since.clone()).build(),
                )
                .await
                .unwrap();
                page.objects.into_iter().find_map(|o| match o.content {
                    Content::Task(t) if t.state == TaskState::Waiting => Some(t),
                    _ => None,
                })
            })
            .await;
            assert!(summary.waiting_request.is_none());
        }
    })
    .await;
}

#[tokio::test]
async fn outline_changes_refresh_tasks_when_blocker_finishes() {
    for goal in [Some("G-1"), None] {
        databases(async |f| {
            let t = team(f).await;
            start(f, &t, vec![pass_fail("Ready")]).await;
            let parent = goal_parent(&t.state, &t.quill, "Parent").await;
            let blocker_parent = match goal {
                Some(_) => parent.clone(),
                None => super::tasks::start(&t.state, &t.quill, SPACE, "Other parent", None).await,
            };
            let blocker = super::tasks::try_plan(
                &t.state, (&t.quill, SPACE), blocker_parent.task_id.expose(), "Blocker", None,
            ).await.unwrap();
            let child = NewTask::builder().title(title("Blocked child"))
                .blocked_by(vec![blocker.key.clone()]).build();
            let child = t.state.run_write(async |w| plan_task(w, &t.quill, SPACE, parent.task_id.expose(), child).await).await.unwrap();
            let before = outline(&t.state, &f.person, at("G-1"), Input::builder().build()).await.unwrap();
            assert!(before.objects.iter().any(|o| matches!(&o.content,
                Content::Task(s) if s.task_id.expose() == child.task_id.expose() && !s.flags.is_empty())));
            claim_and_finish_task(&t.state, &t.quill, &blocker, "Blocker").await;
            let delta = wait_for_outline("unblocked dependent in goal outline", async || {
                let page = outline(&t.state, &f.person, at("G-1"), Input::builder()
                    .since(Some(Text(before.revision.clone()))).build()).await.unwrap();
                page.objects.iter().any(|o| matches!(&o.content,
                    Content::Task(s) if s.task_id.expose() == child.task_id.expose() && s.flags.is_empty()))
                    .then_some(page)
            }).await;
            let full = outline(&t.state, &f.person, at("G-1"), Input::builder().build()).await.unwrap();
            let summary = |page: &lorebay_core::GoalOutline| page.objects.iter().find_map(|o| match &o.content {
                Content::Task(s) if s.task_id.expose() == child.task_id.expose() => Some(serde_json::to_value(s).unwrap()),
                _ => None,
            });
            assert_eq!(summary(&delta), summary(&full));
        }).await;
    }
}

#[tokio::test]
async fn outline_changes_require_full_read_when_proposed_knowledge_changes() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Ready")]).await;
        let task = goal_parent(&t.state, &t.quill, "Improve guide").await;
        let entry = create_entry(&t.state, &f.person, "Guide", "Summary", "Original").await.unwrap();
        let entry_target = VersionedKnowledgeTarget::new(KnowledgeTarget::new(None, Some(entry.key)).unwrap(), 1).unwrap();
        let changes = KnowledgeChanges::new(None, DisplayNameChange::Keep, Some("Better summary".into()), None, None).unwrap();
        let content = PersonRequestContent::Change { target: entry_target.clone(), changes: changes.clone(), rationale: Some("Improve guide".into()) };
        t.state.run_write(async |w| submit_person_request(w, &t.quill, PersonRequestSource::Task(target(&task)), content).await).await.unwrap();
        let before = outline(&t.state, &f.person, at("G-1"), Input::builder().build()).await.unwrap();
        let request = &before.header.as_ref().unwrap().requests[0];
        assert_ne!(request.details.proposals[0].outdated, Some(true));
        t.state.run_write(async |w| change_knowledge_entry(w, &f.person, SPACE, entry_target, changes).await).await.unwrap();
        let after = outline(&t.state, &f.person, at("G-1"), Input::builder().build()).await.unwrap();
        assert_eq!(after.header.as_ref().unwrap().requests[0].details.proposals[0].outdated, Some(true));
        wait_for_outline("reset after proposed knowledge changes", async || {
            let delta = outline(&t.state, &f.person, at("G-1"), Input::builder()
                .since(Some(Text(before.revision.clone()))).build()).await;
            assert!(delta.is_ok() || matches!(&delta, Err(GoalError::Validation { field, .. }) if field == "since"), "{delta:?}");
            delta.is_err().then_some(())
        }).await;
    }).await;
}
