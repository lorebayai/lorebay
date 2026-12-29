use std::sync::Arc;
use std::time::SystemTime;

use lorebay_core::{
    ActorChannel, AskQuestion, Caller, CancelTaskInput, CreatedTask, DecisionInput, FileAt,
    FileVersionDeletion, LibraryState, RelaySignIn, RelayVendor, ReturnTaskInput,
    SUGGESTIONS_SURFACE, SpaceRole, SuggestTaskInput, Suggestion, SuggestionAnchorInput,
    TaskCancelCode, TaskCancelReason, TaskEnding, TaskFinishInput, TaskOutlineContent,
    TaskOutlineInput, TaskReason, TaskResultDraft, TaskResultInput, TaskSettings,
    VerifiedAgentOutcome, VerifiedItemInput, add_person, add_space_member, ask_question,
    cancel_task, claim_task, delete_file_version, deliver_ordinary_arrivals, finish_task,
    list_arrivals, read_task_by_id, read_task_outline, resolve_short_link, return_task,
    suggest_task,
};
use uuid::Uuid;

use super::helpers::{
    Fixture, Gates, SPACE, TestCallerResolver, append, finish_registration, new_task, register,
    target, with_postgres, with_sqlite,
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
async fn send(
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
            delete_file_version(
                write,
                &f.person,
                FileAt {
                    space: SPACE,
                    file: key,
                },
                FileVersionDeletion {
                    version,
                    reason: "Drop bad version".into(),
                    confirm: true,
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
