use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    ActorChannel, AddressSuggestionInput, AskQuestion, Caller, CallerResolver, CancelTaskInput,
    CorrectSuggestionInput, CreatedTask, DecisionInput, DeclineSuggestionInput,
    EraseKnowledgeInput, FileAt, FileVersionDeletion, GoalChanges, KnowledgeTarget, LibraryState,
    NewGoalCheck, NewKnowledgeEntry, NewPlanItem, NewPlanMilestone, NewPlanRevision, NewRound,
    NewRoundReadBack, PersonRequestContent, PersonRequestSource, PursuitTarget,
    ReadBackSuggestionInput, RelaySignIn, RelayVendor, RemovalConfirmation, RequestAudience,
    ReturnTaskInput, SUGGESTIONS_SURFACE, SpaceRole, SuggestTaskInput, Suggestion,
    SuggestionAnchorInput, SuggestionTarget, TaskCancelCode, TaskCancelReason, TaskEnding,
    TaskFinishInput, TaskOutlineContent, TaskOutlineInput, TaskOutlineTextInput, TaskReason,
    TaskResultDraft, TaskResultInput, TaskSettings, VerifiedAgentOutcome, VerifiedItemInput,
    add_person, add_round, add_space_member, address_suggestion, ask_question, cancel_task,
    change_goal, claim_task, correct_suggestion, decline_suggestion, deliver_ordinary_arrivals,
    finish_task, get_goal, list_arrivals, pursue_goal, read_back_suggestion, read_suggestion,
    read_task_by_id, read_task_outline, read_task_outline_text, release_goal, resolve_short_link,
    return_task, revise_plan, set_goal, submit_person_requests, suggest_goal, suggest_task,
    take_over_task, withdraw_suggestion,
};
use lorebay_http::ApiTime;
use sea_orm::DatabaseTransaction;
use tokio::sync::mpsc;
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, Pause, SPACE, TestCallerResolver, append, confirm_delete_file_version,
    confirm_erase_knowledge, finish_registration, new_task, next_pid, register, target,
    with_postgres, with_sqlite,
};
use super::request_reads::RequestReadExt;
use super::task_claims::StepClock;

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_sqlite(async |f, _| run(f).await).await;
    with_postgres(async |f| run(f).await).await;
}

fn released(f: &Fixture) -> LibraryState {
    f.state_with(Gates {
        surfaces: vec![SUGGESTIONS_SURFACE],
        personal_context_erasure: Some(f.personal_context_erasure.clone()),
        ..Gates::default()
    })
}

#[derive(Clone, Copy)]
enum RelayKind {
    Personal,
    Shared,
    Unattended,
}

fn relay_agent(f: &Fixture, mut gates: Gates, kind: RelayKind) -> (LibraryState, Caller) {
    let (posts, unattended) = match kind {
        RelayKind::Personal => (false, false),
        RelayKind::Shared => (true, false),
        RelayKind::Unattended => (false, true),
    };
    let resolver = Arc::new(TestCallerResolver::default());
    let id = Uuid::now_v7().to_string();
    resolver.set_relay_sign_in(
        &id,
        RelaySignIn {
            posts,
            unattended,
            tool_name: "Juno".into(),
            tool_version: None,
            vendor: RelayVendor {
                code: None,
                name: "Juno".into(),
                strength: "self_described".into(),
            },
        },
    );
    gates.surfaces = vec![SUGGESTIONS_SURFACE];
    gates.caller = Some(resolver);
    let state = f.state_with(gates);
    let agent = Caller {
        agent_sign_in_id: Some(id),
        channel: Some(ActorChannel::Mcp),
        ..f.agent.clone()
    };
    (state, agent)
}

fn input(words: impl Into<String>) -> SuggestTaskInput {
    SuggestTaskInput::builder().words(words.into()).build()
}

#[expect(
    clippy::unwrap_used,
    reason = "a refused suggestion fails scenario setup"
)]
pub(super) async fn send(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    words: &str,
) -> Suggestion {
    state
        .run_write(async |write| suggest_task(write, caller, target(task), input(words)).await)
        .await
        .unwrap()
}

#[tokio::test]
async fn suggest_task_keeps_author_and_relay_and_refuses_long_words() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Compare rollout options").await;
        let (state, agent) = relay_agent(f, Gates::default(), RelayKind::Personal);
        let direct = send(&state, &f.person, &task, "Try the\u{202E} smaller rollout").await;
        assert_eq!(direct.words, "Try the smaller rollout");
        assert!(!direct.removed.is_empty());
        let relayed = send(&state, &agent, &task, "My person suggests a staged rollout").await;
        assert_eq!(direct.key, "S-1");
        assert_eq!(direct.author.id.to_string(), f.person.person_id);
        assert!(direct.relayed_by.is_none());
        assert_eq!(relayed.relayed_by.unwrap().id, f.agent.agent().unwrap());
        let read = f.read(&task).await;
        assert_eq!(read.suggestions.len(), 2);
        assert_eq!(read.suggestions[0].expect_full().receipts[0].kind, "sent");
        let error = state
            .run_write(async |write| {
                suggest_task(write, &f.person, target(&task), input("x".repeat(2_001))).await
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), "validation.failed");
        assert_eq!(f.read(&task).await.suggestions.len(), 2);
    })
    .await;
}

#[tokio::test]
async fn suggest_task_delivers_in_order_and_records_pickup() {
    databases(async |f| {
        f.space().await;
        let state = released(f);
        let agent = Caller {
            agent_sign_in_id: Some(Uuid::now_v7().to_string()),
            ..f.agent.clone()
        };
        lorebay_core::record_agent_call(&state, &agent)
            .await
            .unwrap();
        let task = new_task(&state, &agent, "Choose rollout order").await;
        send_anchored(
            &state,
            &f.person,
            &task,
            (&task.key, Some(1)),
            "Start with one region",
        )
        .await;
        send(&state, &f.person, &task, "Then compare error rates").await;
        let second = new_task(&state, &agent, "Roll out second region").await;
        send_anchored(
            &state,
            &f.person,
            &second,
            (&second.key, None),
            "Check metrics after deploy",
        )
        .await;
        assert_delivered_suggestions(&state, &agent, f, &task).await;
    })
    .await;
}

async fn assert_delivered_suggestions(
    state: &LibraryState,
    agent: &Caller,
    f: &Fixture,
    task: &CreatedTask,
) {
    let delivered = deliver_ordinary_arrivals(state, agent).await.unwrap();
    let suggestions: Vec<_> = delivered
        .items
        .iter()
        .filter(|item| item.kind == "suggestion")
        .collect();
    assert_eq!(suggestions.len(), 3);
    assert_eq!(suggestions[0].key.as_deref(), Some("S-1"));
    let words = suggestions[0].words.as_deref().unwrap();
    assert!(words.contains("Suggestion from alice"));
    assert!(words.contains("selected at rev 1"));
    assert_eq!(suggestions[1].key.as_deref(), Some("S-2"));
    assert_eq!(suggestions[2].key.as_deref(), Some("S-3"));
    assert!(
        suggestions[2]
            .words
            .as_deref()
            .unwrap()
            .contains("T-2 · selected at rev 1")
    );
    assert!(
        f.read(task)
            .await
            .suggestions
            .iter()
            .all(|sent| sent.expect_full().receipts[1].kind == "picked_up")
    );
    assert!(
        deliver_ordinary_arrivals(state, agent)
            .await
            .unwrap()
            .items
            .iter()
            .all(|item| item.kind != "suggestion")
    );
}

async fn send_anchored(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    (record, revision): (&str, Option<i64>),
    words: &str,
) -> Suggestion {
    let mut anchored = input(words);
    anchored.on.push(
        SuggestionAnchorInput::builder()
            .record(record.to_owned())
            .revision(revision)
            .build(),
    );
    state
        .run_write(async |write| suggest_task(write, caller, target(task), anchored).await)
        .await
        .unwrap()
}

#[tokio::test]
async fn suggest_task_preserves_pickup_receipt_on_list_arrivals_retry() {
    databases(async |f| {
        f.space().await;
        let state = released(f);
        let agent = Caller {
            agent_sign_in_id: Some(Uuid::now_v7().to_string()),
            ..f.agent.clone()
        };
        lorebay_core::record_agent_call(&state, &agent)
            .await
            .unwrap();
        let task = new_task(&state, &agent, "Check a rollout").await;
        send(&state, &f.person, &task, "Compare the baseline").await;
        let first = list_arrivals(&state, &agent, None).await.unwrap();
        let receipt = f.read(&task).await.suggestions[0].expect_full().receipts[1].at;
        let again = list_arrivals(&state, &agent, None).await.unwrap();
        let ids = |items: lorebay_core::ArrivalsList| {
            items
                .items
                .into_iter()
                .filter(|item| item.kind == "suggestion")
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(first), ids(again));
        assert_eq!(
            f.read(&task).await.suggestions[0].expect_full().receipts[1].at,
            receipt
        );
    })
    .await;
}

#[tokio::test]
async fn suggest_task_stays_unpicked_when_task_ends_and_refuses_done_task() {
    databases(async |f| {
        f.space().await;
        let state = released(f);
        let agent = Caller {
            agent_sign_in_id: Some(Uuid::now_v7().to_string()),
            ..f.agent.clone()
        };
        lorebay_core::record_agent_call(&state, &agent)
            .await
            .unwrap();
        let task = new_task(&state, &agent, "Finish rollout review").await;
        send(&state, &f.person, &task, "Compare another region").await;
        let finish = TaskFinishInput::builder()
            .ending(TaskEnding::Done)
            .result(Some(
                TaskResultInput::try_new(
                    TaskResultDraft::builder()
                        .headline(Some("Compared the regions".into()))
                        .build(),
                )
                .unwrap(),
            ))
            .build();
        state
            .run_write(async |write| finish_task(write, &agent, target(&task), finish).await)
            .await
            .unwrap();
        assert!(
            deliver_ordinary_arrivals(&state, &agent)
                .await
                .unwrap()
                .items
                .iter()
                .all(|item| item.kind != "suggestion")
        );
        let read = f.read(&task).await;
        let first = read.suggestions[0].expect_full();
        assert_eq!(first.receipts.len(), 1);
        assert_eq!(first.waiting.as_deref(), Some("not picked up · T-1 ended"));
        let error = state
            .run_write(async |write| {
                suggest_task(write, &f.person, target(&task), input("Another idea")).await
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), "task.state_invalid");
    })
    .await;
}

#[tokio::test]
async fn suggest_task_limits_author_per_hour() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Review first rollout").await;
        let other = f.task("Review second rollout").await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let (state, agent) = relay_agent(
            f,
            Gates {
                clock: Some(clock.clone()),
                task_timers: Some(TaskSettings::builder().suggestions_per_hour(2_u32).build()),
                ..Gates::default()
            },
            RelayKind::Personal,
        );
        send(&state, &f.person, &task, "Start small").await;
        send(&state, &agent, &other, "Watch the error rate").await;
        let error = state
            .run_write(async |write| {
                suggest_task(
                    write,
                    &f.person,
                    target(&task),
                    input("Pause between regions"),
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(error.code(), "suggestion.too_many");
        assert_eq!(f.read(&task).await.suggestions.len(), 1);
        clock.advance(3_600);
        send(&state, &f.person, &task, "Pause between regions").await;
        assert_eq!(f.read(&task).await.suggestions.len(), 2);
    })
    .await;
}

#[tokio::test]
async fn suggest_task_refuses_viewer_and_unreleased_surface() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Compare release notes").await;
        let unsupported = f
            .state
            .run_write(async |write| {
                suggest_task(write, &f.person, target(&task), input("Another option")).await
            })
            .await
            .unwrap_err();
        assert_eq!(unsupported.code(), "server.feature_unsupported");
        let viewer = Caller {
            person_id: Uuid::now_v7().to_string(),
            ..f.person.clone()
        };
        f.state
            .run_write(async |write| {
                add_person(
                    write,
                    &viewer.tenant_id,
                    viewer.tenant_kind,
                    &viewer.person_id,
                    lorebay_core::PersonDetails::new("viewer".into(), "Viewer".into()).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
        add_space_member(&f.state, &f.person, SPACE, "viewer", SpaceRole::Viewer)
            .await
            .unwrap();
        let state = released(f);
        let refused = state
            .run_write(async |write| {
                suggest_task(write, &viewer, target(&task), input("Another option")).await
            })
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "access.role_not_allowed");
        assert!(f.read(&task).await.suggestions.is_empty());
    })
    .await;
}

#[tokio::test]
async fn suggestion_link_refuses_other_tenant() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Compare release plans").await;
        let state = released(f);
        let sent = send(&state, &f.person, &task, "Use the staged plan").await;
        let token = sent
            .short_link
            .unwrap()
            .rsplit('/')
            .next()
            .unwrap()
            .to_owned();
        let linked = resolve_short_link(&state, &f.person, "n", &token, None)
            .await
            .unwrap();
        assert_eq!(linked["id"], sent.id);
        assert_eq!(linked["target"]["key"], task.key);
        assert!(matches!(
            resolve_short_link(&state, &f.person, "t", &token, None).await,
            Err(lorebay_core::LinkReadError::NotFound)
        ));
        let other = super::isolation::other_tenant(f).await;
        assert!(matches!(
            resolve_short_link(&state, &other, "n", &token, None).await,
            Err(lorebay_core::LinkReadError::NotFound)
        ));
        assert!(
            read_task_by_id(&state, &other, task.task_id.expose(), None)
                .await
                .is_err()
        );
        assert_eq!(f.read(&task).await.suggestions[0].expect_full().key, "S-1");
    })
    .await;
}

#[tokio::test]
async fn suggest_task_obeys_configured_length_without_truncating_history() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Compare rollout limits").await;
        send(
            &released(f),
            &f.person,
            &task,
            "Keep the existing long suggestion",
        )
        .await;
        let small = f.state_with(Gates {
            surfaces: vec![SUGGESTIONS_SURFACE],
            texts: Some(
                lorebay_core::TextSettings::builder()
                    .suggestion(12_usize)
                    .build(),
            ),
            ..Gates::default()
        });
        let refused = small
            .run_write(async |write| {
                suggest_task(write, &f.person, target(&task), input("x".repeat(13))).await
            })
            .await
            .unwrap_err();
        assert_eq!(refused.code(), "validation.failed");
        assert!(refused.message().english().contains("12"));
        let retained = read_task_by_id(&small, &f.person, task.task_id.expose(), None)
            .await
            .unwrap();
        assert_eq!(retained.suggestions.len(), 1);
        assert_eq!(
            retained.suggestions[0].expect_full().words,
            "Keep the existing long suggestion"
        );
    })
    .await;
}

#[tokio::test]
async fn suggest_task_refuses_shared_and_unattended_relays_without_charging_limit() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Compare rollout options").await;
        for (kind, expected_phrase) in [
            (
                RelayKind::Shared,
                "Suggest in Lorebay; this sign-in cannot relay.",
            ),
            (
                RelayKind::Unattended,
                "An unattended run can't relay alice's suggestions",
            ),
        ] {
            let (state, caller) = relay_agent(
                f,
                Gates {
                    task_timers: Some(TaskSettings::builder().suggestions_per_hour(1_u32).build()),
                    ..Gates::default()
                },
                kind,
            );
            let refused = state
                .run_write(async |write| {
                    suggest_task(write, &caller, target(&task), input("Try another way")).await
                })
                .await
                .unwrap_err();
            assert_eq!(refused.code(), "request.relay_not_allowed");
            assert!(
                refused.message().english().contains(expected_phrase),
                "{}",
                refused.message().english()
            );
        }
        let (state, _) = relay_agent(
            f,
            Gates {
                task_timers: Some(TaskSettings::builder().suggestions_per_hour(1_u32).build()),
                ..Gates::default()
            },
            RelayKind::Personal,
        );
        send(&state, &f.person, &task, "Still within hourly allowance").await;
        let read = f.read(&task).await;
        assert_eq!(read.suggestions.len(), 1);
    })
    .await;
}

#[tokio::test]
async fn suggest_task_anchors_track_live_revisions_and_canceled_v1_results() {
    databases(async |f| {
        f.space().await;
        let state = released(f);
        assert_file_and_checkpoint_anchors(f, &state).await;
        assert_erased_historical_file_version_anchor(f, &state).await;
        assert_canceled_v1_anchors(f, &state).await;
    })
    .await;
}

async fn assert_file_and_checkpoint_anchors(f: &Fixture, state: &LibraryState) {
    let (task, file_key, checkpoint_id, request_key) = seed_anchor_records(f).await;
    let past = SuggestTaskInput::builder()
        .words("Too high revision")
        .on(vec![
            SuggestionAnchorInput::builder()
                .record(file_key.clone())
                .revision(Some(3))
                .build(),
        ])
        .build();
    let past_err = state
        .run_write(async |write| suggest_task(write, &f.person, target(&task), past).await)
        .await
        .unwrap_err();
    assert_eq!(past_err.code(), "validation.failed");
    let anchored = SuggestTaskInput::builder()
        .words("Check the earlier file and checkpoint")
        .on(vec![
            SuggestionAnchorInput::builder()
                .record(file_key.clone())
                .revision(Some(1))
                .build(),
            SuggestionAnchorInput::builder()
                .record(file_key.clone())
                .revision(Some(2))
                .build(),
            SuggestionAnchorInput::builder()
                .record(checkpoint_id)
                .build(),
            SuggestionAnchorInput::builder()
                .record(request_key.clone())
                .build(),
        ])
        .build();
    let sent = state
        .run_write(async |write| suggest_task(write, &f.person, target(&task), anchored).await)
        .await
        .unwrap();
    assert_eq!(sent.on[0].words, "F-1 · selected at rev 1, now rev 2");
    assert_eq!(sent.on[1].words, "F-1 · selected at rev 2");
    assert_eq!(sent.on[2].words, "checkpoint 2 · selected at rev 1");
    assert_eq!(
        sent.on[3].words,
        format!("{request_key} · selected at rev 1")
    );
    drop_file_version(f, &file_key, 2).await;
    let after_erase = f.read(&task).await;
    let erased_anchors = &after_erase.suggestions[0].expect_full().on;
    assert_eq!(erased_anchors[0].words, "F-1 · selected at rev 1");
    assert_eq!(erased_anchors[1].words, "F-1 · outdated");
}

async fn seed_two_file_versions(f: &Fixture, task: &CreatedTask) -> String {
    let file_v1 = finish_registration(
        f,
        task,
        register(&f.state, &f.streams, &f.agent, task).await,
    )
    .await;
    let _file_v2 = finish_registration(
        f,
        task,
        register(&f.state, &f.streams, &f.agent, task).await,
    )
    .await;
    file_v1.key
}

async fn suggest_file_versions(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    (words, file_key, versions): (&str, &str, &[i64]),
) -> Result<Suggestion, lorebay_core::SuggestionError> {
    let on: Vec<_> = versions
        .iter()
        .map(|&version| {
            SuggestionAnchorInput::builder()
                .record(file_key.to_owned())
                .revision(Some(version))
                .build()
        })
        .collect();
    let input = SuggestTaskInput::builder().words(words).on(on).build();
    state
        .run_write(async |write| suggest_task(write, caller, target(task), input).await)
        .await
}

async fn assert_erased_historical_file_version_anchor(f: &Fixture, state: &LibraryState) {
    let task = new_task(state, &f.agent, "Erased historical file version").await;
    let file_key = seed_two_file_versions(f, &task).await;
    let sent = suggest_file_versions(
        state,
        &f.person,
        &task,
        ("Compare v1 and v2", &file_key, &[1, 2]),
    )
    .await
    .unwrap();
    assert_eq!(
        sent.on[0].words,
        format!("{file_key} · selected at rev 1, now rev 2")
    );
    assert_eq!(sent.on[1].words, format!("{file_key} · selected at rev 2"));
    drop_file_version(f, &file_key, 1).await;
    let after_erase = f.read(&task).await;
    let erased_anchors = &after_erase.suggestions[0].expect_full().on;
    assert_eq!(erased_anchors[0].words, format!("{file_key} · outdated"));
    assert_eq!(
        erased_anchors[1].words,
        format!("{file_key} · selected at rev 2")
    );
    let refused = suggest_file_versions(
        state,
        &f.person,
        &task,
        ("Select erased v1", &file_key, &[1]),
    )
    .await
    .unwrap_err();
    assert_eq!(refused.code(), "validation.failed");
    let sent_v2 =
        suggest_file_versions(state, &f.person, &task, ("Select live v2", &file_key, &[2]))
            .await
            .unwrap();
    assert_eq!(
        sent_v2.on[0].words,
        format!("{file_key} · selected at rev 2")
    );
}

async fn seed_anchor_records(f: &Fixture) -> (CreatedTask, String, String, String) {
    let task = f.task("Anchor lifecycle").await;
    let file_key = seed_two_file_versions(f, &task).await;
    let checkpoint = append(&f.state, &f.agent, &task, "First step").await;
    let asked = f
        .state
        .run_write(async |write| {
            ask_question(
                write,
                &f.agent,
                SPACE,
                AskQuestion::builder()
                    .to(f.person.person_id.clone())
                    .question("Which route?".to_owned())
                    .task_id(Some(task.task_id.clone()))
                    .wait(false)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let request_key = asked.request.details.key.unwrap();
    (task, file_key, checkpoint.checkpoint.id, request_key)
}

async fn drop_file_version(f: &Fixture, key: &str, version: i64) {
    f.state
        .run_write(async |write| {
            confirm_delete_file_version(
                write,
                &f.person,
                FileAt {
                    space: SPACE,
                    file: key,
                },
                FileVersionDeletion {
                    version,
                    reason: "Drop bad version".into(),
                    confirm: RemovalConfirmation::Preview,
                },
            )
            .await
        })
        .await
        .unwrap();
}

async fn finish_v1_with_decision_and_check(
    f: &Fixture,
    state: &LibraryState,
) -> (CreatedTask, String, String) {
    let v1_task = new_task(state, &f.agent, "Deliver then cancel").await;
    let v1_result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Shipped v1".into()))
            .decisions(vec![DecisionInput::builder().choice("Ship v1").build()])
            .verified(vec![
                VerifiedItemInput::builder()
                    .what("Check v1")
                    .outcome(VerifiedAgentOutcome::Pass)
                    .build(),
            ])
            .build(),
    )
    .unwrap();
    state
        .run_write(async |write| {
            finish_task(
                write,
                &f.agent,
                target(&v1_task),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Done)
                    .result(Some(v1_result))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let v1_outline = read_task_outline(
        state,
        &f.person,
        SPACE,
        &v1_task.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap();
    let v1_decision_id = v1_outline
        .objects
        .iter()
        .find_map(|item| {
            matches!(item.content, TaskOutlineContent::Decision(..)).then(|| item.id.clone())
        })
        .unwrap();
    let v1_verified_key = f.read(&v1_task).await.task.result.unwrap().verified[0]
        .key
        .clone();
    (v1_task, v1_decision_id, v1_verified_key)
}

async fn assert_canceled_v1_anchors(f: &Fixture, state: &LibraryState) {
    let (v1_task, v1_decision_id, v1_verified_key) =
        finish_v1_with_decision_and_check(f, state).await;
    return_and_reclaim(f, state, &v1_task).await;
    let v1_anchored = SuggestTaskInput::builder()
        .words("Revisit v1 decision and check")
        .on(vec![
            SuggestionAnchorInput::builder()
                .record(v1_decision_id)
                .build(),
            SuggestionAnchorInput::builder()
                .record(v1_verified_key.clone())
                .build(),
        ])
        .build();
    let sent_v1 = state
        .run_write(async |write| {
            suggest_task(write, &f.person, target(&v1_task), v1_anchored).await
        })
        .await
        .unwrap();
    assert_eq!(sent_v1.on[0].current_revision, None);
    assert_eq!(sent_v1.on[0].words, "the 1st decision of v1 · outdated");
    let working_read = f.read(&v1_task).await;
    assert_eq!(
        working_read.suggestions[0].expect_full().on[0].words,
        "the 1st decision of v1 · outdated"
    );
    state
        .run_write(async |write| {
            cancel_task(
                write,
                &f.agent,
                target(&v1_task),
                CancelTaskInput::builder()
                    .reason(TaskCancelReason::Agent {
                        code: TaskCancelCode::Stopped,
                        words: TaskReason::try_from("Stopped after return".to_owned()).unwrap(),
                        of: None,
                    })
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let canceled_read = f.read(&v1_task).await;
    let canceled_anchors = &canceled_read.suggestions[0].expect_full().on;
    assert_eq!(canceled_anchors[0].current_revision, Some(1));
    assert_eq!(
        canceled_anchors[0].words,
        "the 1st decision of v1 · selected at rev 1"
    );
    assert_eq!(canceled_anchors[1].current_revision, Some(1));
    assert_eq!(
        canceled_anchors[1].words,
        format!("{v1_verified_key} · selected at rev 1")
    );
}

async fn return_and_reclaim(f: &Fixture, state: &LibraryState, task: &CreatedTask) {
    state
        .run_write(async |write| {
            return_task(
                write,
                &f.person,
                target(task),
                ReturnTaskInput::builder()
                    .version(1)
                    .reason(TaskReason::try_from("Check v1".to_owned()).unwrap())
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| claim_task(write, &f.agent, target(task)).await)
        .await
        .unwrap();
}

fn suggestion_target(id: &str) -> SuggestionTarget<'_> {
    SuggestionTarget {
        path_space: None,
        suggestion_id: id,
    }
}

#[tokio::test]
async fn withdraw_suggestion_prevents_delivery_and_refuses_non_author_or_picked_up() {
    databases(async |f| {
        f.space().await;
        let (state, personal_agent) = relay_agent(f, Gates::default(), RelayKind::Personal);
        lorebay_core::record_agent_call(&state, &personal_agent)
            .await
            .unwrap();
        let task = new_task(&state, &personal_agent, "Handle withdrawals").await;
        let s1 = send(&state, &f.person, &task, "Skip the extra query").await;
        let s2 = send(&state, &personal_agent, &task, "Relayed suggestion").await;
        let s3 = send(&state, &f.person, &task, "Keep the retry bounded").await;
        assert_non_author_withdraw_refused(f, &state, &s1.id).await;
        assert_withdraw_before_and_after_pickup(f, &state, &personal_agent, (&s1, &s2, &s3)).await;
    })
    .await;
}

async fn assert_non_author_withdraw_refused(
    f: &Fixture,
    state: &LibraryState,
    suggestion_id: &str,
) {
    let other = Caller {
        person_id: Uuid::now_v7().to_string(),
        ..f.person.clone()
    };
    state
        .run_write(async |write| {
            add_person(
                write,
                &other.tenant_id,
                other.tenant_kind,
                &other.person_id,
                lorebay_core::PersonDetails::new("bob".into(), "Bob".into()).unwrap(),
            )
            .await
        })
        .await
        .unwrap();
    let non_member = read_suggestion(state, &other, suggestion_target(suggestion_id))
        .await
        .unwrap_err();
    assert_eq!(non_member.code(), "suggestion.not_found");
    add_space_member(state, &f.person, SPACE, "bob", SpaceRole::Contributor)
        .await
        .unwrap();
    let err = state
        .run_write(async |write| {
            withdraw_suggestion(write, &other, suggestion_target(suggestion_id)).await
        })
        .await
        .unwrap_err();
    assert_eq!(err.code(), "access.role_not_allowed");
}

async fn assert_withdraw_before_and_after_pickup(
    f: &Fixture,
    state: &LibraryState,
    personal_agent: &Caller,
    (s1, s2, s3): (&Suggestion, &Suggestion, &Suggestion),
) {
    let withdrawn = state
        .run_write(async |write| {
            withdraw_suggestion(write, &f.person, suggestion_target(&s1.id)).await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert_eq!(withdrawn.receipts[1].kind, "withdrawn");
    assert!(withdrawn.waiting.is_none());

    let relayed_withdrawn = state
        .run_write(async |write| {
            withdraw_suggestion(write, personal_agent, suggestion_target(&s2.id)).await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert_eq!(relayed_withdrawn.receipts[1].kind, "withdrawn");

    let delivered = deliver_ordinary_arrivals(state, personal_agent)
        .await
        .unwrap();
    let arrived_keys: Vec<_> = delivered
        .items
        .iter()
        .filter(|item| item.kind == "suggestion")
        .filter_map(|item| item.key.as_deref())
        .collect();
    assert_eq!(arrived_keys, vec![s3.key.as_str()]);

    let after_pickup = state
        .run_write(async |write| {
            withdraw_suggestion(write, &f.person, suggestion_target(&s3.id)).await
        })
        .await
        .unwrap_err();
    assert_eq!(after_pickup.code(), "suggestion.already_picked_up");
    let detail = after_pickup.message().english();
    assert!(detail.contains("was picked up at"), "{detail}");
    assert!(detail.contains("so it can't be withdrawn."), "{detail}");
}

#[tokio::test]
async fn address_and_decline_suggestion_enforce_receipt_order_and_update_checkpoint_next() {
    databases(async |f| {
        f.space().await;
        let state = released(f);
        lorebay_core::record_agent_call(&state, &f.agent)
            .await
            .unwrap();
        let task = new_task(&state, &f.agent, "Check suggestion answers").await;
        let cp = append(&state, &f.agent, &task, "Initial step").await;
        let s1 = send(&state, &f.person, &task, "Try smaller batches").await;
        let s2 = send(&state, &f.person, &task, "Record the decision").await;

        let before_pickup = state
            .run_write(async |write| {
                address_suggestion(
                    write,
                    &f.agent,
                    suggestion_target(&s1.id),
                    AddressSuggestionInput::builder()
                        .by(cp.checkpoint.id.clone())
                        .build(),
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(before_pickup.code(), "suggestion.state_invalid");

        deliver_ordinary_arrivals(&state, &f.agent).await.unwrap();
        assert_decline_and_recipient_checks(f, &state, &task, &cp.checkpoint.id, &s1).await;
        assert_address_by_decision_and_next_clear(f, &state, &task, &s2).await;
        let answer = finish_with_person_answer(f, &state, &task, &f.agent).await;
        let read = read_task_by_id(&state, &f.person, task.task_id.expose(), None)
            .await
            .unwrap();
        let value = serde_json::to_value(read.task).unwrap();
        assert_eq!(value["stepped_in"]["suggestions"][0]["id"], s2.id);
        assert_eq!(
            value["stepped_in"]["suggestions"].as_array().unwrap().len(),
            1
        );
        assert_eq!(value["stepped_in"]["answers"][0]["id"], answer);
        assert_eq!(value["stepped_in"]["answers"].as_array().unwrap().len(), 1);
        assert_eq!(value["stepped_in"]["answers"][0]["decided_by"], "alice");
        assert!(
            value["stepped_in"]["answers"][0]["decided_at"]
                .as_str()
                .and_then(ApiTime::parse_utc)
                .is_some()
        );
        assert!(
            value["stepped_in"]["answers"][0]["resolution"]["outcome"]
                .as_str()
                .unwrap()
                .contains("Use the private route")
        );
        assert_stepped_in_policy_and_erasure(f, &state, &task, &answer).await;
    })
    .await;
}

async fn assert_stepped_in_policy_and_erasure(
    f: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    answer: &str,
) {
    assert_stepped_in_policy(f, task, answer).await;
    assert_stepped_in_erasure(f, state).await;
    assert_stepped_in_expired_hold(f, state).await;
}

async fn seed_held_task_question(f: &Fixture, state: &LibraryState, task: &CreatedTask) -> String {
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..f.person.clone()
    };
    let question: AskQuestion = serde_json::from_value(serde_json::json!({
        "to": web.person_id(),
        "question": "Which region?",
        "task_id": task.task_id.expose(),
        "wait": false,
        "options": [{"label": "Europe"}, {"label": "Asia"}],
    }))
    .unwrap();
    let asked = state
        .run_write(async |write| ask_question(write, &f.agent, SPACE, question).await)
        .await
        .unwrap()
        .request;
    let words = serde_json::to_value(asked.details.words.as_ref().unwrap()).unwrap();
    let option_id = words["options"][0]["id"].as_str().unwrap();
    let answer: lorebay_core::RequestAnswer = serde_json::from_value(serde_json::json!({
        "option": option_id,
        "hold": true,
    }))
    .unwrap();
    state
        .run_write(async |write| {
            lorebay_core::answer_request(write, &web, SPACE, &asked.details.id, answer).await
        })
        .await
        .unwrap();
    asked.details.id
}

async fn assert_stepped_in_expired_hold(f: &Fixture, state: &LibraryState) {
    let held_task = new_task(state, &f.agent, "Task with expired held answer").await;
    let request_id = seed_held_task_question(f, state, &held_task).await;
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished before hold settled".into()))
            .build(),
    )
    .unwrap();
    state
        .run_write(async |write| {
            finish_task(
                write,
                &f.agent,
                target(&held_task),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Done)
                    .result(Some(result))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    super::person_requests::backdate(f, &request_id)
        .await
        .unwrap();
    let read = read_task_by_id(state, &f.person, held_task.task_id.expose(), None)
        .await
        .unwrap();
    let answers = read.task.stepped_in.unwrap().answers;
    assert_eq!(
        answers.len(),
        1,
        "expired held answer should appear in stepped_in"
    );
    let item = answers[0].expect_full();
    assert_eq!(item.id, request_id);
    assert_eq!(item.status, lorebay_core::PersonRequestStatus::Resolved);
    assert_eq!(item.decided_by.as_deref(), Some("alice"));
    assert_eq!(item.resolution.as_ref().unwrap().outcome, "Europe");
}

async fn assert_stepped_in_policy(f: &Fixture, task: &CreatedTask, answer: &str) {
    let restricted = f.state_with(Gates {
        surfaces: vec![SUGGESTIONS_SURFACE],
        caller_policy: Some(Arc::new(super::declined_duplicates::RefuseReadTarget {
            operation: "get_request",
            target: answer.to_owned(),
            agent_only: false,
        })),
        ..Gates::default()
    });
    let policy_read = read_task_by_id(&restricted, &f.person, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        policy_read.task.stepped_in.unwrap().answers.is_empty(),
        "get_request policy refusal should hide answer from stepped_in"
    );
}

async fn seed_approved_task_knowledge(
    f: &Fixture,
    state: &LibraryState,
    erased_task: &CreatedTask,
) -> (String, String, String) {
    let proposed = state
        .run_write(async |write| {
            submit_person_requests(
                write,
                &f.agent,
                PersonRequestSource::Task(target(erased_task)),
                vec![PersonRequestContent::Create {
                    entry: NewKnowledgeEntry::new(
                        "Erased task guide".into(),
                        None,
                        "Summary".into(),
                        "Body".into(),
                    )
                    .unwrap(),
                    rationale: Some("Improve the guide".into()),
                }],
            )
            .await
        })
        .await
        .unwrap()
        .remove(0)
        .person_request;
    let proposal = &proposed.details.proposals[0];
    let approved =
        super::person_requests::approve(state, &f.person, &proposal.id, proposal.hash.clone())
            .await
            .unwrap();
    let entry_key = approved.details.proposals[0].target.key.clone().unwrap();
    (
        proposed.details.id,
        entry_key,
        proposal.proposed_title.clone(),
    )
}

async fn assert_stepped_in_erasure(f: &Fixture, state: &LibraryState) {
    let erased_task = new_task(state, &f.agent, "Task with erased knowledge proposal").await;
    let (request_id, entry_key, title) = seed_approved_task_knowledge(f, state, &erased_task).await;
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished before erasure".into()))
            .build(),
    )
    .unwrap();
    state
        .run_write(async |write| {
            finish_task(
                write,
                &f.agent,
                target(&erased_task),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Done)
                    .result(Some(result))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let before_erase = read_task_by_id(state, &f.person, erased_task.task_id.expose(), None)
        .await
        .unwrap();
    assert_eq!(
        before_erase.task.stepped_in.unwrap().answers[0]
            .expect_full()
            .id,
        request_id
    );
    state
        .run_write(async |write| {
            confirm_erase_knowledge(
                write,
                &f.person,
                SPACE,
                EraseKnowledgeInput {
                    version: None,
                    target: Some(KnowledgeTarget::from_reference(entry_key).unwrap()),
                    proposal: None,
                    confirm: RemovalConfirmation::Preview,
                    name: Some(title),
                },
            )
            .await
        })
        .await
        .unwrap();
    let after_erase = read_task_by_id(state, &f.person, erased_task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        after_erase.task.stepped_in.unwrap().answers.is_empty(),
        "erased knowledge proposal request should be omitted from stepped_in"
    );
}

async fn assert_decline_and_recipient_checks(
    f: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    cp_id: &str,
    s1: &Suggestion,
) {
    let cp_after_pickup = append(state, &f.agent, task, "Picked up suggestions").await;
    assert!(
        cp_after_pickup
            .next
            .as_deref()
            .is_some_and(|next| next.contains(&s1.key) && next.contains(&s1.id)),
        "{:?}",
        cp_after_pickup.next
    );
    let other_agent = f.agent_named(&f.person, "Other agent").await;
    let wrong_recipient = state
        .run_write(async |write| {
            address_suggestion(
                write,
                &other_agent,
                suggestion_target(&s1.id),
                AddressSuggestionInput::builder()
                    .by(cp_id.to_owned())
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(wrong_recipient.code(), "suggestion.not_recipient");
    let other_task = new_task(state, &f.agent, "Another task").await;
    let other_cp = append(state, &f.agent, &other_task, "Other step").await;
    let foreign_by = state
        .run_write(async |write| {
            address_suggestion(
                write,
                &f.agent,
                suggestion_target(&s1.id),
                AddressSuggestionInput::builder()
                    .by(other_cp.checkpoint.id)
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(foreign_by.code(), "validation.failed");
    assert_decline_validation_and_success(f, state, s1).await;
}

async fn assert_decline_validation_and_success(f: &Fixture, state: &LibraryState, s1: &Suggestion) {
    let empty_reason = state
        .run_write(async |write| {
            decline_suggestion(
                write,
                &f.agent,
                suggestion_target(&s1.id),
                DeclineSuggestionInput::builder().reason("   ").build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(empty_reason.code(), "validation.failed");
    let declined = state
        .run_write(async |write| {
            decline_suggestion(
                write,
                &f.agent,
                suggestion_target(&s1.id),
                DeclineSuggestionInput::builder()
                    .reason("Batch size is already fixed")
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert_eq!(declined.receipts.last().unwrap().kind, "declined");
    assert_eq!(
        declined.receipts.last().unwrap().reason.as_deref(),
        Some("Batch size is already fixed")
    );
}

async fn assert_address_by_decision_and_next_clear(
    f: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    s2: &Suggestion,
) {
    let cp_before = append(state, &f.agent, task, "Still has suggestion").await;
    assert!(
        cp_before
            .next
            .as_deref()
            .is_some_and(|next| next.contains(&s2.key)),
        "{:?}",
        cp_before.next
    );
    finish_and_reopen_with_decision(f, state, task).await;
    let decision_id = read_task_outline(
        state,
        &f.agent,
        SPACE,
        &task.key,
        TaskOutlineInput::builder().build(),
    )
    .await
    .unwrap()
    .objects
    .into_iter()
    .find_map(|item| matches!(item.content, TaskOutlineContent::Decision(..)).then_some(item.id))
    .unwrap();

    let addressed = state
        .run_write(async |write| {
            address_suggestion(
                write,
                &f.agent,
                suggestion_target(&s2.id),
                AddressSuggestionInput::builder().by(decision_id).build(),
            )
            .await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    let addressed_receipt = addressed.receipts.last().unwrap();
    assert_eq!(addressed_receipt.kind, "addressed");
    let by = addressed_receipt.by.as_ref().unwrap();
    assert_eq!(by.kind, "decision");
    assert_eq!(by.label, "the 1st decision of v1");

    let cp_done = append(state, &f.agent, task, "All suggestions answered").await;
    assert!(cp_done.next.is_none(), "{:?}", cp_done.next);

    let second_answer = state
        .run_write(async |write| {
            decline_suggestion(
                write,
                &f.agent,
                suggestion_target(&s2.id),
                DeclineSuggestionInput::builder().reason("Too late").build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(second_answer.code(), "suggestion.state_invalid");
}

async fn finish_and_reopen_with_decision(f: &Fixture, state: &LibraryState, task: &CreatedTask) {
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Recorded v1 decision".into()))
            .decisions(vec![
                DecisionInput::builder().choice("Use staged retry").build(),
            ])
            .build(),
    )
    .unwrap();
    state
        .run_write(async |write| {
            finish_task(
                write,
                &f.agent,
                target(task),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Done)
                    .result(Some(result))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    return_and_reclaim(f, state, task).await;
}

#[tokio::test]
async fn concealed_suggestion_stays_unacknowledged_until_personal_session_picks_it_up() {
    databases(async |f| {
        f.space().await;
        let (state, shared_agent, personal_agent) = concealed_test_agents(f);
        lorebay_core::record_agent_call(&state, &shared_agent)
            .await
            .unwrap();
        list_arrivals(&state, &personal_agent, None).await.unwrap();
        let task = new_task(&state, &shared_agent, "Move concealed suggestion").await;
        let sent = send(&state, &f.person, &task, "Keep the private hint").await;

        let shared_first = list_arrivals(&state, &shared_agent, None).await.unwrap();
        let shared_notice = shared_first
            .items
            .iter()
            .find(|item| item.kind == "suggestion")
            .unwrap();
        assert!(
            shared_notice
                .words
                .as_deref()
                .unwrap()
                .starts_with("A suggestion is waiting · open in Lorebay: "),
            "{:?}",
            shared_notice.words
        );
        assert_eq!(
            f.read(&task).await.suggestions[0]
                .expect_full()
                .receipts
                .len(),
            1
        );
        let shared_seen_retry = list_arrivals(&state, &shared_agent, Some(&shared_notice.id))
            .await
            .unwrap();
        assert!(
            shared_seen_retry
                .items
                .iter()
                .all(|item| item.kind != "suggestion")
        );

        assert_shared_outline_concealed(&state, &shared_agent, &task, (true, false)).await;
        assert_personal_pickup_and_shared_waiting_wording(
            f,
            &state,
            (&shared_agent, &personal_agent),
            &task,
            &sent,
        )
        .await;
        assert_shared_outline_concealed(&state, &shared_agent, &task, (false, true)).await;
        assert_shared_result_concealed(f, &state, &task, (&shared_agent, &personal_agent)).await;
    })
    .await;
}

struct SessionAudienceResolver {
    shared_sign_in: String,
    inner: TestCallerResolver,
}

impl CallerResolver for SessionAudienceResolver {
    fn resolve<'a>(
        &'a self,
        headers: &'a HeaderMap,
        extensions: &'a Extensions,
    ) -> BoxFuture<'a, anyhow::Result<Option<Caller>>> {
        self.inner.resolve(headers, extensions)
    }

    fn relay_sign_in_in_transaction<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Option<RelaySignIn>>> {
        self.inner.relay_sign_in_in_transaction(transaction, caller)
    }

    fn request_audience_in_transaction<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<RequestAudience>> {
        let audience = if caller.agent_sign_in_id.as_deref() == Some(self.shared_sign_in.as_str()) {
            RequestAudience::SharedChannel
        } else {
            RequestAudience::Direct
        };
        Box::pin(async move { Ok(audience) })
    }
}

fn concealed_test_agents(f: &Fixture) -> (LibraryState, Caller, Caller) {
    let resolver = TestCallerResolver::default();
    let shared_sign_in = Uuid::now_v7().to_string();
    let personal_sign_in = Uuid::now_v7().to_string();
    let relay = |posts| RelaySignIn {
        posts,
        unattended: false,
        tool_name: "Juno".into(),
        tool_version: None,
        vendor: RelayVendor {
            code: None,
            name: "Juno".into(),
            strength: "self_described".into(),
        },
    };
    resolver.set_relay_sign_in(&shared_sign_in, relay(true));
    resolver.set_relay_sign_in(&personal_sign_in, relay(false));
    let state = f.state_with(Gates {
        surfaces: vec![SUGGESTIONS_SURFACE],
        caller: Some(Arc::new(SessionAudienceResolver {
            shared_sign_in: shared_sign_in.clone(),
            inner: resolver,
        })),
        ..Gates::default()
    });
    let shared_agent = Caller {
        agent_sign_in_id: Some(shared_sign_in),
        agent_session_key: Some("shared-session".into()),
        channel: Some(ActorChannel::Mcp),
        ..f.agent.clone()
    };
    let personal_agent = Caller {
        agent_sign_in_id: Some(personal_sign_in),
        agent_session_key: Some("personal-session".into()),
        channel: Some(ActorChannel::Mcp),
        ..f.agent.clone()
    };
    (state, shared_agent, personal_agent)
}

async fn assert_shared_outline_concealed(
    state: &LibraryState,
    shared_agent: &Caller,
    task: &CreatedTask,
    (expect_waiting, expect_picked_up): (bool, bool),
) {
    let outline = read_task_outline_text(
        state,
        shared_agent,
        target(task),
        TaskOutlineTextInput::builder().build(),
    )
    .await
    .unwrap();
    assert_eq!(
        outline
            .text
            .contains("A suggestion is waiting · open in Lorebay: "),
        expect_waiting,
        "{}",
        outline.text
    );
    assert_eq!(
        outline
            .text
            .contains("A suggestion has ended · open in Lorebay: "),
        expect_picked_up,
        "{}",
        outline.text
    );
    assert!(
        !outline.text.contains("Keep the private hint"),
        "{}",
        outline.text
    );
    assert!(!outline.text.contains("S-1"), "{}", outline.text);
}

async fn assert_shared_suggestion_say(
    state: &LibraryState,
    shared_agent: &Caller,
    task: &CreatedTask,
    prefix: &str,
) {
    let read = read_task_by_id(state, shared_agent, task.task_id.expose(), None)
        .await
        .unwrap();
    assert!(
        matches!(
            &read.suggestions[0],
            lorebay_core::RequestRead::Waiting { say, .. } if say.starts_with(prefix)
        ),
        "{:?}",
        read.suggestions[0]
    );
}

async fn assert_personal_pickup_and_shared_waiting_wording(
    f: &Fixture,
    state: &LibraryState,
    (shared_agent, personal_agent): (&Caller, &Caller),
    task: &CreatedTask,
    sent: &Suggestion,
) {
    state
        .run_write(async |write| claim_task(write, personal_agent, target(task)).await)
        .await
        .unwrap();
    let personal_arrivals = deliver_ordinary_arrivals(state, personal_agent)
        .await
        .unwrap();
    let arrived = personal_arrivals
        .items
        .iter()
        .find(|item| item.kind == "suggestion")
        .unwrap();
    assert_eq!(arrived.key.as_deref(), Some(sent.key.as_str()));
    assert!(
        arrived
            .words
            .as_deref()
            .unwrap()
            .contains("Keep the private hint")
    );
    assert_eq!(
        f.read(task).await.suggestions[0].expect_full().receipts[1].kind,
        "picked_up"
    );

    assert_shared_suggestion_say(
        state,
        shared_agent,
        task,
        "A suggestion is waiting · open in Lorebay: ",
    )
    .await;
    assert_shared_outline_concealed(state, shared_agent, task, (true, true)).await;

    assert_shared_decline_concealed(state, shared_agent, &sent.id).await;
    assert_shared_suggestion_say(
        state,
        shared_agent,
        task,
        "A suggestion has ended · open in Lorebay: ",
    )
    .await;
}

async fn assert_shared_decline_concealed(
    state: &LibraryState,
    shared_agent: &Caller,
    suggestion_id: &str,
) {
    let declined = state
        .run_write(async |write| {
            decline_suggestion(
                write,
                shared_agent,
                suggestion_target(suggestion_id),
                DeclineSuggestionInput::builder()
                    .reason("Already handled")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let declined_json = serde_json::to_value(&declined).unwrap();
    assert!(
        declined_json["say"]
            .as_str()
            .is_some_and(|say| say.starts_with("A suggestion has ended · open in Lorebay: ")),
        "{declined_json}"
    );
    assert!(
        !declined_json.to_string().contains("Keep the private hint"),
        "{declined_json}"
    );
}

#[tokio::test]
async fn withdraw_suggestion_refuses_shared_and_unattended_relays() {
    databases(async |f| {
        f.space().await;
        let task = f.task("Handle relay withdrawals").await;
        let s1 = send(&released(f), &f.person, &task, "Keep the first check").await;
        for (kind, expected_phrase) in [
            (
                RelayKind::Shared,
                "Withdraw in Lorebay; this sign-in cannot relay.",
            ),
            (
                RelayKind::Unattended,
                "An unattended run can't relay alice's suggestions",
            ),
        ] {
            let (state, caller) = relay_agent(f, Gates::default(), kind);
            let refused = state
                .run_write(async |write| {
                    withdraw_suggestion(write, &caller, suggestion_target(&s1.id)).await
                })
                .await
                .unwrap_err();
            assert_eq!(refused.code(), "request.relay_not_allowed");
            assert!(
                refused.message().english().contains(expected_phrase),
                "{}",
                refused.message().english()
            );
        }
        assert_eq!(
            f.read(&task).await.suggestions[0]
                .expect_full()
                .receipts
                .len(),
            1
        );
    })
    .await;
}

#[tokio::test]
async fn takeover_holder_sees_checkpoint_next_and_answers_prior_suggestions() {
    databases(async |f| {
        f.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let timers = TaskSettings::builder()
            .claim_lease(Duration::from_secs(10))
            .lapse(Duration::from_secs(86_400))
            .build();
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: Some(timers),
            surfaces: vec![SUGGESTIONS_SURFACE],
            personal_context_erasure: Some(f.personal_context_erasure.clone()),
            ..Gates::default()
        });
        lorebay_core::record_agent_call(&state, &f.agent)
            .await
            .unwrap();
        let task = new_task(&state, &f.agent, "Takeover answer check").await;
        let s1 = send(&state, &f.person, &task, "First prior suggestion").await;
        let s2 = send(&state, &f.person, &task, "Second prior suggestion").await;
        deliver_ordinary_arrivals(&state, &f.agent).await.unwrap();

        let other_agent = f.agent_named(&f.person, "Second agent").await;
        lorebay_core::record_agent_call(&state, &other_agent)
            .await
            .unwrap();
        clock.advance(15);
        state
            .run_write(async |write| take_over_task(write, &other_agent, target(&task)).await)
            .await
            .unwrap();

        assert_takeover_holder_answers(&state, &f.agent, &other_agent, &task, (&s1, &s2)).await;
    })
    .await;
}

async fn assert_takeover_holder_answers(
    state: &LibraryState,
    previous_agent: &Caller,
    holder_agent: &Caller,
    task: &CreatedTask,
    (s1, s2): (&Suggestion, &Suggestion),
) {
    let cp = append(state, holder_agent, task, "Took over with picked-up work").await;
    assert!(
        cp.next
            .as_deref()
            .is_some_and(|next| next.contains(&s1.key) && next.contains(&s1.id)),
        "{:?}",
        cp.next
    );
    let displaced = state
        .run_write(async |write| {
            address_suggestion(
                write,
                previous_agent,
                suggestion_target(&s1.id),
                AddressSuggestionInput::builder()
                    .by(cp.checkpoint.id.clone())
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(displaced.code(), "suggestion.not_recipient");
    assert!(
        displaced.to_string().contains("now with Second agent"),
        "{displaced}"
    );

    let addressed = state
        .run_write(async |write| {
            address_suggestion(
                write,
                holder_agent,
                suggestion_target(&s1.id),
                AddressSuggestionInput::builder()
                    .by(cp.checkpoint.id)
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert_eq!(addressed.receipts.last().unwrap().kind, "addressed");
    assert_takeover_holder_declines_second(state, previous_agent, holder_agent, task, s2).await;
}

async fn assert_takeover_holder_declines_second(
    state: &LibraryState,
    previous_agent: &Caller,
    holder_agent: &Caller,
    task: &CreatedTask,
    s2: &Suggestion,
) {
    let cp_mid = append(
        state,
        holder_agent,
        task,
        "Addressed first prior suggestion",
    )
    .await;
    assert!(
        cp_mid
            .next
            .as_deref()
            .is_some_and(|next| next.contains(&s2.key)),
        "{:?}",
        cp_mid.next
    );
    let declined = state
        .run_write(async |write| {
            decline_suggestion(
                write,
                holder_agent,
                suggestion_target(&s2.id),
                DeclineSuggestionInput::builder()
                    .reason("Handled in the takeover plan")
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert_eq!(declined.receipts.last().unwrap().kind, "declined");
    let cp_done = append(state, holder_agent, task, "All prior suggestions handled").await;
    assert!(cp_done.next.is_none(), "{:?}", cp_done.next);
    assert_finished_takeover_refuses_prior_agent(
        state,
        (previous_agent, holder_agent),
        task,
        s2,
        &cp_done.checkpoint.id,
    )
    .await;
}

#[tokio::test]
async fn erase_declined_suggestion_notifies_declining_agent() {
    databases(async |f| {
        f.space().await;
        let clock = Arc::new(StepClock::at(SystemTime::now()));
        let timers = TaskSettings::builder()
            .claim_lease(Duration::from_secs(10))
            .lapse(Duration::from_secs(86_400))
            .build();
        let state = f.state_with(Gates {
            clock: Some(clock.clone()),
            task_timers: Some(timers),
            surfaces: vec![SUGGESTIONS_SURFACE],
            personal_context_erasure: Some(f.personal_context_erasure.clone()),
            ..Gates::default()
        });
        lorebay_core::record_agent_call(&state, &f.agent)
            .await
            .unwrap();
        let task = new_task(&state, &f.agent, "Takeover decline writer").await;
        let s1 = send(&state, &f.person, &task, "Check this").await;
        deliver_ordinary_arrivals(&state, &f.agent).await.unwrap();

        let other_agent = f.agent_named(&f.person, "Second agent").await;
        lorebay_core::record_agent_call(&state, &other_agent)
            .await
            .unwrap();
        clock.advance(15);
        state
            .run_write(async |write| take_over_task(write, &other_agent, target(&task)).await)
            .await
            .unwrap();
        state
            .run_write(async |write| {
                decline_suggestion(
                    write,
                    &other_agent,
                    suggestion_target(&s1.id),
                    DeclineSuggestionInput::builder()
                        .reason("Declined by takeover holder")
                        .build(),
                )
                .await
            })
            .await
            .unwrap();
        let record = lorebay_core::resolve_operator_record(&f.database, task.task_id.expose())
            .await
            .unwrap();
        let now = (Uuid::now_v7(), lorebay_types::now_millis().unwrap());
        let erased = state
            .run_write(async |write| {
                lorebay_core::erase_record_field(write, &record, "suggestions.1.reason", now).await
            })
            .await
            .unwrap();
        assert_eq!(erased.writer_agent, other_agent.agent_id());
    })
    .await;
}

async fn assert_finished_takeover_refuses_prior_agent(
    state: &LibraryState,
    (previous_agent, holder_agent): (&Caller, &Caller),
    task: &CreatedTask,
    s2: &Suggestion,
    cp_id: &str,
) {
    let finish = TaskFinishInput::builder()
        .ending(TaskEnding::Done)
        .result(Some(
            TaskResultInput::try_new(
                TaskResultDraft::builder()
                    .headline(Some("Finished after takeover".into()))
                    .build(),
            )
            .unwrap(),
        ))
        .build();
    state
        .run_write(async |write| finish_task(write, holder_agent, target(task), finish).await)
        .await
        .unwrap();
    let displaced = state
        .run_write(async |write| {
            address_suggestion(
                write,
                previous_agent,
                suggestion_target(&s2.id),
                AddressSuggestionInput::builder()
                    .by(cp_id.to_owned())
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(displaced.code(), "suggestion.not_recipient");
    assert!(
        displaced.to_string().contains("now with Second agent"),
        "{displaced}"
    );
}

fn goal_at(key: &str) -> PursuitTarget<'_> {
    PursuitTarget {
        path_space: Some(SPACE),
        goal_id: key,
    }
}

async fn setup_goal_suggestion_fixture(
    f: &Fixture,
) -> (LibraryState, Caller, String, String, String) {
    f.space().await;
    let state = released(f);
    lorebay_core::record_agent_call(&state, &f.agent)
        .await
        .unwrap();
    let mut terms = super::goals::input();
    terms.checks = vec![NewGoalCheck {
        wording: Some("Checks pass".into()),
        evidence_needed: None,
        kind: None,
        target: None,
        decider: None,
    }];
    let goal = state
        .run_write(async |write| set_goal(write, &f.person, SPACE, terms).await)
        .await
        .unwrap();
    state
        .run_write(async |write| pursue_goal(write, &f.agent, goal_at("G-1")).await)
        .await
        .unwrap();
    let (_, plan_id) = state
        .run_write(async |write| {
            revise_plan(
                write,
                &f.agent,
                goal_at("G-1"),
                NewPlanRevision {
                    base: 0,
                    reason: "Initial plan".into(),
                    milestones: vec![NewPlanMilestone {
                        key: None,
                        name: "Phase 1".into(),
                        serves: vec!["C-1".into()],
                    }],
                    items: vec![NewPlanItem {
                        title: Some("First task".into()),
                        brief: Some("Do the first check".into()),
                        milestone: Some("#1".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    finish_goal_suggestion_fixture(f, &state, goal.id, plan_id).await
}

async fn finish_goal_suggestion_fixture(
    f: &Fixture,
    state: &LibraryState,
    goal_id: Uuid,
    plan_id: Uuid,
) -> (LibraryState, Caller, String, String, String) {
    let plan = lorebay_core::read_plan_revision(state, &f.agent, &goal_id.to_string(), plan_id)
        .await
        .unwrap();
    let round = state
        .run_write(async |write| {
            add_round(
                write,
                &f.agent,
                goal_at("G-1"),
                NewRound {
                    headline: "Round one".into(),
                    decisions: vec![DecisionInput::builder().choice("Use cache").build()],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    (
        state.clone(),
        f.agent_named(&f.person, "Harbor").await,
        goal_id.to_string(),
        plan.created[0].key.clone(),
        round.id.to_string(),
    )
}

#[tokio::test]
async fn goal_suggestions_support_anchors_read_backs_corrections_and_plan_addresses() {
    databases(async |f| {
        let (state, harbor, goal_id, task_key, round_id) = setup_goal_suggestion_fixture(f).await;

        let unreleased_goal = f
            .state
            .run_write(async |write| {
                suggest_goal(write, &f.person, goal_at("G-1"), input("Hidden")).await
            })
            .await
            .unwrap_err();
        assert_eq!(unreleased_goal.code(), "server.feature_unsupported");
        let unreleased_round = f
            .state
            .run_write(async |write| {
                add_round(
                    write,
                    &f.agent,
                    goal_at("G-1"),
                    NewRound {
                        headline: "R".into(),
                        read_backs: vec![NewRoundReadBack {
                            suggestion: "S-1".into(),
                            as_line: "Restate".into(),
                        }],
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(
            unreleased_round.problem().unwrap().code.code,
            "server.feature_unsupported"
        );
        let unreleased_plan = f
            .state
            .run_write(async |write| {
                revise_plan(
                    write,
                    &f.agent,
                    goal_at("G-1"),
                    NewPlanRevision {
                        base: 1,
                        reason: "Check".into(),
                        addresses: Some("S-1".into()),
                        ..Default::default()
                    },
                )
                .await
            })
            .await
            .unwrap_err();
        assert_eq!(
            unreleased_plan.problem().unwrap().code.code,
            "server.feature_unsupported"
        );

        assert_goal_anchor_and_link_lifecycle(f, &state, &harbor, (&goal_id, &task_key, &round_id))
            .await;
    })
    .await;
}

async fn assert_goal_anchor_and_link_lifecycle(
    f: &Fixture,
    state: &LibraryState,
    harbor: &Caller,
    (goal_id, task_key, round_id): (&str, &str, &str),
) {
    let anchors = vec![
        SuggestionAnchorInput::builder().record("G-1").build(),
        SuggestionAnchorInput::builder().record("C-1").build(),
        SuggestionAnchorInput::builder().record("M1").build(),
        SuggestionAnchorInput::builder().record(task_key).build(),
        SuggestionAnchorInput::builder().record(round_id).build(),
        SuggestionAnchorInput::builder().record("D-1").build(),
    ];
    let s1 = state
        .run_write(async |write| {
            suggest_goal(
                write,
                &f.person,
                goal_at("G-1"),
                SuggestTaskInput::builder()
                    .words("Revisit M1 and D-1")
                    .on(anchors)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(s1.on.len(), 6);
    assert_eq!(s1.goal_id.as_deref(), Some(goal_id));
    assert!(s1.task_id.is_none());

    let token = s1
        .short_link
        .as_deref()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let link = resolve_short_link(state, &f.person, "n", token, None)
        .await
        .unwrap();
    assert_eq!(link["target"]["kind"], "goal");
    assert_eq!(link["target"]["key"], "G-1");

    let arrived = deliver_ordinary_arrivals(state, &f.agent).await.unwrap();
    assert!(
        arrived.items.iter().any(|item| item.kind == "suggestion"
            && item.words.as_deref().is_some_and(|w| w.contains("on G-1"))),
        "{:?}",
        arrived.items
    );

    assert_goal_address_without_read_back_and_change(f, state, harbor, &s1).await;
    assert_goal_read_backs_corrections_and_takeover(f, state, harbor, goal_id).await;
}

async fn assert_goal_address_without_read_back_and_change(
    f: &Fixture,
    state: &LibraryState,
    harbor: &Caller,
    s1: &Suggestion,
) {
    let err_non_pursuer = state
        .run_write(async |write| {
            read_back_suggestion(
                write,
                harbor,
                suggestion_target(&s1.id),
                ReadBackSuggestionInput::builder()
                    .as_line("Restate")
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(err_non_pursuer.code(), "suggestion.not_recipient");

    handover_goal_pursuit(state, &f.agent, harbor).await;
    // The warning names the answering agent, even when a different agent picked it up.
    state
        .run_write(async |write| {
            address_suggestion(
                write,
                harbor,
                suggestion_target(&s1.id),
                AddressSuggestionInput::builder().by("D-1").build(),
            )
            .await
        })
        .await
        .unwrap();
    let read_warn = get_goal(state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    let s1_read = read_warn.suggestions[0].expect_full();
    assert_eq!(
        s1_read.receipts.last().and_then(|r| r.note.as_deref()),
        Some("Harbor didn't restate it first")
    );
    handover_goal_pursuit(state, harbor, &f.agent).await;
    assert_goal_change_outdates_anchor(f, state).await;
}

async fn handover_goal_pursuit(state: &LibraryState, previous: &Caller, next: &Caller) {
    state
        .run_write(async |write| {
            release_goal(write, previous, goal_at("G-1"), "Handing over").await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| pursue_goal(write, next, goal_at("G-1")).await)
        .await
        .unwrap();
}

async fn assert_goal_change_outdates_anchor(f: &Fixture, state: &LibraryState) {
    // Outdate check + milestone/task anchors.
    state
        .run_write(async |write| {
            change_goal(
                write,
                &f.person,
                SPACE,
                "G-1",
                GoalChanges {
                    version: 1,
                    title: Some("Launch v2".into()),
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    let after_change = get_goal(state, &f.person, SPACE, "G-1", None)
        .await
        .unwrap();
    assert!(
        after_change.suggestions[0].expect_full().on[0]
            .words
            .contains("selected at rev 1, now rev 2")
    );
}

async fn assert_goal_read_backs_corrections_and_takeover(
    f: &Fixture,
    state: &LibraryState,
    harbor: &Caller,
    goal_id: &str,
) {
    let s2 = state
        .run_write(async |write| {
            suggest_goal(write, &f.person, goal_at("G-1"), input("Drop M1 step")).await
        })
        .await
        .unwrap();
    let s_unpicked = state
        .run_write(async |write| {
            suggest_goal(write, &f.person, goal_at("G-1"), input("Withdrawable")).await
        })
        .await
        .unwrap();
    state
        .run_write(async |write| {
            withdraw_suggestion(write, &f.person, suggestion_target(&s_unpicked.id)).await
        })
        .await
        .unwrap();

    deliver_ordinary_arrivals(state, &f.agent).await.unwrap();
    assert_bad_round_read_backs(f, state, &s2).await;

    // Valid read-back via add_round + correction + plan revision addresses.
    state
        .run_write(async |write| {
            add_round(
                write,
                &f.agent,
                goal_at("G-1"),
                NewRound {
                    headline: "Read back s2".into(),
                    read_backs: vec![NewRoundReadBack {
                        suggestion: s2.id.clone(),
                        as_line: "Drop M1 from plan".into(),
                    }],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    let s3 = state
        .run_write(async |write| {
            correct_suggestion(
                write,
                &f.person,
                suggestion_target(&s2.id),
                CorrectSuggestionInput::builder()
                    .words("Keep task 1, drop only M1")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    assert_eq!(s3.corrects.as_deref(), Some(s2.key.as_str()));
    assert_goal_plan_addresses_and_takeover(f, state, harbor, goal_id, (&s2, &s3)).await;
}

async fn assert_goal_plan_addresses_and_takeover(
    f: &Fixture,
    state: &LibraryState,
    harbor: &Caller,
    goal_id: &str,
    (s2, s3): (&Suggestion, &Suggestion),
) {
    let (_, plan_rev2_id) = state
        .run_write(async |write| {
            revise_plan(
                write,
                &f.agent,
                goal_at("G-1"),
                NewPlanRevision {
                    base: 1,
                    reason: "Adjust per suggestion".into(),
                    addresses: Some(s2.key.clone()),
                    items: vec![NewPlanItem {
                        title: Some("Replacement".into()),
                        brief: Some("Updated item".into()),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap();
    let rev2_read = lorebay_core::read_plan_revision(state, &f.agent, goal_id, plan_rev2_id)
        .await
        .unwrap();
    assert_eq!(rev2_read.plan.number, 2);
    let s2_after = read_suggestion(state, &f.person, suggestion_target(&s2.id))
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert!(
        s2_after
            .receipts
            .last()
            .unwrap()
            .by
            .as_ref()
            .is_some_and(|b| b.label.starts_with("Plan changed:")),
        "{:?}",
        s2_after.receipts
    );
    assert_goal_takeover_suggestion_decline(state, f, harbor, s3).await;
}

async fn assert_bad_round_read_backs(f: &Fixture, state: &LibraryState, s2: &Suggestion) {
    let bad_round = state
        .run_write(async |write| {
            add_round(
                write,
                &f.agent,
                goal_at("G-1"),
                NewRound {
                    headline: "Bad read backs".into(),
                    read_backs: vec![
                        NewRoundReadBack {
                            suggestion: s2.id.clone(),
                            as_line: "Drop M1".into(),
                        },
                        NewRoundReadBack {
                            suggestion: "missing-id".into(),
                            as_line: "Missing".into(),
                        },
                    ],
                    ..Default::default()
                },
            )
            .await
        })
        .await
        .unwrap_err();
    assert_eq!(bad_round.problem().unwrap().code.code, "not_found.generic");
    assert!(
        get_goal(state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .suggestions
            .iter()
            .map(|s| s.expect_full())
            .find(|s| s.id == s2.id)
            .unwrap()
            .receipts
            .iter()
            .all(|r| r.kind != "read_back")
    );
}

async fn assert_goal_takeover_suggestion_decline(
    state: &LibraryState,
    f: &Fixture,
    harbor: &Caller,
    s3: &Suggestion,
) {
    // Pickup s3 by first pursuer, hand over pursuit to Harbor, then Harbor answers s3.
    deliver_ordinary_arrivals(state, &f.agent).await.unwrap();
    state
        .run_write(async |write| {
            release_goal(write, &f.agent, goal_at("G-1"), "Handing over").await
        })
        .await
        .unwrap();
    assert_released_pursuer_cannot_read_back(state, f, s3).await;
    state
        .run_write(async |write| pursue_goal(write, harbor, goal_at("G-1")).await)
        .await
        .unwrap();
    state
        .run_write(async |write| {
            read_back_suggestion(
                write,
                harbor,
                suggestion_target(&s3.id),
                ReadBackSuggestionInput::builder()
                    .as_line("Keep task 1, drop M1")
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let declined = state
        .run_write(async |write| {
            decline_suggestion(
                write,
                harbor,
                suggestion_target(&s3.id),
                DeclineSuggestionInput::builder()
                    .reason("Milestone already removed")
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .expect_full()
        .clone();
    assert_eq!(declined.receipts.last().unwrap().kind, "declined");
}

async fn assert_released_pursuer_cannot_read_back(
    state: &LibraryState,
    f: &Fixture,
    s3: &Suggestion,
) {
    let released = state
        .run_write(async |write| {
            read_back_suggestion(
                write,
                &f.agent,
                suggestion_target(&s3.id),
                ReadBackSuggestionInput::builder()
                    .as_line("Keep task 1, drop M1")
                    .build(),
            )
            .await
        })
        .await
        .unwrap_err();
    let problem = lorebay_core::GoalError::Suggestion(Box::new(released))
        .problem()
        .unwrap();
    assert_eq!(problem.code.code, "suggestion.not_recipient");
    assert_eq!(
        problem.detail.english(),
        format!("Only G-1's pursuing agent can answer {}.", s3.key)
    );
}

#[tokio::test]
async fn goal_suggestion_unpicked_after_pursuit_ends_never_revives() {
    databases(async |f| {
        let (state, _, _, _, _) = setup_goal_suggestion_fixture(f).await;
        let sent = state
            .run_write(async |write| {
                suggest_goal(
                    write,
                    &f.person,
                    goal_at("G-1"),
                    input("Check docs before release"),
                )
                .await
            })
            .await
            .unwrap();
        state
            .run_write(async |write| release_goal(write, &f.agent, goal_at("G-1"), "Paused").await)
            .await
            .unwrap();
        let read = get_goal(&state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap();
        let waiting = read.suggestions[0]
            .expect_full()
            .waiting
            .as_deref()
            .unwrap_or_default();
        assert!(waiting.contains("not picked up"), "{waiting}");
        assert!(waiting.contains("stopped pursuing G-1"), "{waiting}");

        state
            .run_write(async |write| pursue_goal(write, &f.agent, goal_at("G-1")).await)
            .await
            .unwrap();
        let arrived = deliver_ordinary_arrivals(&state, &f.agent).await.unwrap();
        assert!(
            !arrived.items.iter().any(|item| item.kind == "suggestion"),
            "{:?}",
            arrived.items
        );
        let after = read_suggestion(&state, &f.person, suggestion_target(&sent.id))
            .await
            .unwrap()
            .expect_full()
            .clone();
        assert_eq!(after.receipts.len(), 1);
        assert_eq!(after.receipts[0].kind, "sent");
    })
    .await;
}

#[tokio::test]
async fn address_suggestion_waits_for_takeover_and_refuses_displaced_holder() {
    with_postgres(assert_answer_loses_after_takeover_race).await;
}

async fn assert_answer_loses_after_takeover_race(f: &Fixture) {
    f.space().await;
    let clock = Arc::new(StepClock::at(SystemTime::now()));
    let timers = TaskSettings::builder()
        .claim_lease(Duration::from_secs(10))
        .lapse(Duration::from_secs(86_400))
        .build();
    let state = f.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers.clone()),
        surfaces: vec![SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    lorebay_core::record_agent_call(&state, &f.agent)
        .await
        .unwrap();
    let task = new_task(&state, &f.agent, "Takeover race check").await;
    let cp = append(&state, &f.agent, &task, "Before takeover").await;
    let s1 = send(&state, &f.person, &task, "Keep batch size small").await;
    deliver_ordinary_arrivals(&state, &f.agent).await.unwrap();
    let other = f.agent_named(&f.person, "Second agent").await;
    lorebay_core::record_agent_call(&state, &other)
        .await
        .unwrap();
    clock.advance(15);
    run_takeover_answer_race(f, clock, timers, (&task, &s1, &cp.checkpoint.id, &other)).await;
}

async fn run_takeover_answer_race(
    f: &Fixture,
    clock: Arc<StepClock>,
    timers: TaskSettings,
    (task, s1, cp_id, other): (&CreatedTask, &Suggestion, &str, &Caller),
) {
    let pause = Pause::default();
    let takeover_state = f.state_with(Gates {
        clock: Some(clock.clone()),
        task_timers: Some(timers),
        before_commit: Some(pause.gate()),
        surfaces: vec![SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    let (task_copy, other_copy) = (task.clone(), other.clone());
    let takeover = tokio::spawn(async move {
        takeover_state
            .run_write(async |write| take_over_task(write, &other_copy, target(&task_copy)).await)
            .await
    });
    pause.reached().await;
    let (pid_tx, mut pid) = mpsc::unbounded_channel();
    let answer_state = f.state_with(Gates {
        clock: Some(clock),
        report_pid: Some(pid_tx),
        surfaces: vec![SUGGESTIONS_SURFACE],
        ..Gates::default()
    });
    let (previous, suggestion_id, cp_id) = (f.agent.clone(), s1.id.clone(), cp_id.to_owned());
    let mut answer = tokio::spawn(async move {
        answer_state
            .run_write(async |write| {
                address_suggestion(
                    write,
                    &previous,
                    suggestion_target(&suggestion_id),
                    AddressSuggestionInput::builder().by(cp_id).build(),
                )
                .await
            })
            .await
    });
    let early = tokio::select! {
        result = &mut answer => Some(result.unwrap()),
        () = f.wait_for_lock(next_pid(&mut pid).await) => None,
    };
    pause.release();
    takeover.await.unwrap().unwrap();
    let err = match early {
        Some(result) => result,
        None => answer.await.unwrap(),
    }
    .unwrap_err();
    assert_eq!(err.code(), "suggestion.not_recipient");
    let stored = f.read(task).await.suggestions[0].expect_full().clone();
    assert_eq!(stored.receipts.last().unwrap().kind, "picked_up");
}

async fn ask_result_question(
    f: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    agent: &Caller,
) -> String {
    state
        .run_write(async |write| {
            ask_question(
                write,
                agent,
                SPACE,
                AskQuestion::builder()
                    .to(f.person.person_id.clone())
                    .question("Which private route?")
                    .task_id(Some(task.task_id.clone()))
                    .wait(false)
                    .build(),
            )
            .await
        })
        .await
        .unwrap()
        .request
        .details
        .id
}

pub(super) async fn finish_with_person_answer(
    f: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    agent: &Caller,
) -> String {
    let answer = ask_result_question(f, state, task, agent).await;
    state
        .run_write(async |write| {
            lorebay_core::answer_request(
                write,
                &f.person,
                SPACE,
                &answer,
                lorebay_core::RequestAnswer::builder()
                    .text(Some("Use the private route".into()))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    let withdrawn = ask_result_question(f, state, task, agent).await;
    state
        .run_write(async |write| {
            lorebay_core::withdraw_person_request(
                write,
                agent,
                lorebay_core::PersonRequestTarget::Id(&withdrawn),
                None,
            )
            .await
        })
        .await
        .unwrap();
    let result = TaskResultInput::try_new(
        TaskResultDraft::builder()
            .headline(Some("Finished with people's input".into()))
            .build(),
    )
    .unwrap();
    state
        .run_write(async |write| {
            finish_task(
                write,
                agent,
                target(task),
                TaskFinishInput::builder()
                    .ending(TaskEnding::Done)
                    .result(Some(result))
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    answer
}

async fn assert_shared_result_concealed(
    f: &Fixture,
    state: &LibraryState,
    task: &CreatedTask,
    agents: (&Caller, &Caller),
) {
    let (shared, personal) = agents;
    let sent = send(state, &f.person, task, "Private addressed hint").await;
    deliver_ordinary_arrivals(state, personal).await.unwrap();
    let cp = append(state, personal, task, "Applied the hint").await;
    state
        .run_write(async |write| {
            address_suggestion(
                write,
                personal,
                suggestion_target(&sent.id),
                AddressSuggestionInput::builder()
                    .by(cp.checkpoint.id)
                    .build(),
            )
            .await
        })
        .await
        .unwrap();
    finish_with_person_answer(f, state, task, personal).await;
    let read = read_task_by_id(state, shared, task.task_id.expose(), None)
        .await
        .unwrap();
    let value = serde_json::to_value(read.task).unwrap();
    assert!(
        value["stepped_in"]["suggestions"][0]["say"]
            .as_str()
            .unwrap()
            .starts_with("A suggestion has ended")
    );
    assert!(value["stepped_in"]["answers"][0]["say"].is_string());
    let shown = value["stepped_in"].to_string();
    for private in [
        "Private addressed hint",
        "Use the private route",
        "Which private route?",
        "alice",
    ] {
        assert!(!shown.contains(private), "{shown}");
    }
}
