use crate::helpers;
use std::sync::Arc;

use lorebay_core::{
    ActorChannel, GoalAcknowledgement, GoalAnswer, GoalBlock, GoalHealthValue, HandOff,
    LibraryState, PersonRequestTarget, REQUEST_REMINDER_DUE, WaitingRequestFilters, ack_goal,
    add_request_reminders, answer_goal, block_goal, goal_updates_due, hand_off_request,
    list_relayed_decisions, not_me_request, read_person_request, record_request_opening_if_needed,
    withdraw_person_request,
};
use lorebay_http::ApiTime;

use crate::catch_up::shared_channel_state;
use crate::helpers::{Gates, RefuseRead, change_space_member_role, wait_for_events};
use crate::request_reads::RequestReadExt;

use super::confirming::{RelayTeam, confirm_not_me, relay_setup};
use super::health::tick;
use super::pursuit::{arrivals, at, clocked, drop_key, pursue, read};
use super::*;

#[tokio::test]
async fn relayed_blocked_goal_answer_requires_goal_read_access() {
    databases(async |f| {
        let team = relayed_block_answer(f).await;
        block_for(&team.state, &team.quill, &team.sam).await;
        acknowledge(
            &team.state,
            &team.juno,
            "2099-12-31T12:00:00Z",
            Some("Will reply Friday."),
        )
        .await
        .unwrap();
        let visible = list_relayed_decisions(&team.state, &team.sam, page(), Default::default())
            .await
            .unwrap();
        assert_eq!(visible.total, 2);
        let state = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_goal",
                space_id: None,
            })),
            ..Gates::default()
        });
        let result = list_relayed_decisions(&state, &team.sam, page(), Default::default())
            .await
            .unwrap();
        assert_eq!(result.total, 0);
        assert!(result.items.is_empty());
    })
    .await;
}

#[tokio::test]
async fn relayed_blocked_goal_answer_shows_recorded_words_and_pursuer() {
    databases(async |f| {
        let team = relayed_block_answer(f).await;
        let result = list_relayed_decisions(
            &team.state,
            &team.sam,
            page(),
            WaitingRequestFilters {
                kind: Some("blocked_goal".into()),
                agent: Some("Quill".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        let decision = result.items[0].expect_full();
        assert_eq!(decision.outcome, "Use the team vault");
        assert_eq!(
            decision.relay.quote.as_deref(),
            Some("The login lives in our vault.")
        );
        assert_eq!(
            decision.relay.attribution.as_deref(),
            Some("relayed by Quill, working on G-1")
        );
    })
    .await;
}

async fn relayed_block_answer(f: &Fixture) -> RelayTeam {
    let team = relay_setup(f, input().checks, (true, false)).await;
    let blocked = team
        .state
        .run_write(async |write| {
            block_goal(
                write,
                &team.quill,
                at("G-1"),
                GoalBlock {
                    on: team.sam.person_id().into(),
                    needs: "Vendor login".into(),
                },
            )
            .await
        })
        .await
        .unwrap();
    team.state
        .run_write(async |write| {
            answer_goal(
                write,
                &team.quill,
                at("G-1"),
                GoalAnswer {
                    request: Some(blocked.waiting[0].expect_full().request.key.clone()),
                    answer: "Use the team vault".into(),
                    quote: Some("The login lives in our vault.".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    team
}

#[tokio::test]
async fn block_waits_for_named_person_and_answer_reaches_pursuer() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        pursue(&f.state, &f.agent, "G-1").await.unwrap();
        arrivals(f, &f.agent).await;
        let block = GoalBlock {
            on: sam.person_id().into(),
            needs: "Vendor login".into(),
        };
        let refused = f
            .state
            .run_write(async |write| block_goal(write, &f.person, at("G-1"), block.clone()).await)
            .await
            .unwrap_err();
        assert_eq!(refused.problem().unwrap().code.code, "goal.not_pursuer");
        let blocked = f
            .state
            .run_write(async |write| block_goal(write, &f.agent, at("G-1"), block.clone()).await)
            .await
            .unwrap();
        assert_eq!(blocked.health.health, Some(GoalHealthValue::BlockedGoal));
        super::health::assert_recipients(f, "BlockGoal", &[]).await;
        let request = blocked.waiting[0].expect_full();
        assert_eq!(request.waits_on.id, uid(sam.person_id()));
        assert_eq!(request.needs.as_deref(), Some("Vendor login"));
        super::assert_list_waiting(&f.state, &f.person, "G-1").await;
        let answer = GoalAnswer {
            request: Some(request.request.key.clone()),
            answer: "Use the team vault".into(),
            quote: None,
        };
        let refused = f
            .state
            .run_write(async |write| answer_goal(write, &f.person, at("G-1"), answer.clone()).await)
            .await
            .unwrap_err();
        assert_eq!(refused.problem().unwrap().code.code, "request.not_decider");
        let answered = f
            .state
            .run_write(async |write| answer_goal(write, &sam, at("G-1"), answer.clone()).await)
            .await
            .unwrap();
        assert!(answered.waiting.is_empty());
        assert_ne!(answered.health.health, Some(GoalHealthValue::BlockedGoal));
        assert!(arrivals(f, &f.agent).await.iter().any(|(kind, words)| {
            kind == "goal_answered" && words.contains("Use the team vault")
        }));
        let history = super::history::history(&f.state, &f.person, Some(1)).await;
        let events = &history.items[0].events;
        let id = request.request.id;
        let events: Vec<_> = events.iter().filter(|e| e.id == id).collect();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].kind, "blocked");
        assert_eq!(events[1].kind, "unblocked");
        assert!(events[0].words.contains(&request.waits_on.name));
        assert!(events[0].words.contains("Vendor login"));
        assert!(events[1].words.contains("Use the team vault"));
    })
    .await;
}

#[tokio::test]
async fn ending_goal_words_block_withdrawal_reason() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        pursue(&f.state, &f.agent, "G-1").await.unwrap();
        let blocked = f
            .state
            .run_write(async |w| {
                block_goal(
                    w,
                    &f.agent,
                    at("G-1"),
                    GoalBlock {
                        on: f.person.person_id().into(),
                        needs: "Vendor login".into(),
                    },
                )
                .await
            })
            .await
            .unwrap();
        let key = &blocked.waiting[0].expect_full().request.key;
        drop_key(&f.state, &f.person, "G-1").await;
        let request = read_person_request(&f.state, &f.person, SPACE, key)
            .await
            .unwrap();
        assert_eq!(request.details.reason.as_deref(), Some("G-1 is dropped."));
        let history = super::history::history(&f.state, &f.person, Some(1)).await;
        let ended = history.items[0]
            .events
            .iter()
            .find(|e| e.id == blocked.waiting[0].expect_full().request.id && e.kind == "unblocked")
            .unwrap();
        assert_eq!(ended.words, "Block withdrawn: G-1 is dropped.");
        assert!(ended.by.is_empty());
    })
    .await;
}

#[tokio::test]
async fn withdrawing_block_without_reason_keeps_history_complete() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        pursue(&f.state, &f.agent, "G-1").await.unwrap();
        let blocked = f
            .state
            .run_write(async |w| {
                block_goal(
                    w,
                    &f.agent,
                    at("G-1"),
                    GoalBlock {
                        on: f.person.person_id().into(),
                        needs: "Vendor login".into(),
                    },
                )
                .await
            })
            .await
            .unwrap();
        let id = blocked.waiting[0].expect_full().request.id;
        f.state
            .run_write(async |w| {
                withdraw_person_request(w, &f.agent, PersonRequestTarget::Id(&id.to_string()), None)
                    .await
            })
            .await
            .unwrap();
        let history = super::history::history(&f.state, &f.person, Some(1)).await;
        let ended = history.items[0]
            .events
            .iter()
            .find(|e| e.id == id && e.kind == "unblocked")
            .unwrap();
        assert_eq!(ended.words, "Block withdrawn");
    })
    .await;
}

#[tokio::test]
async fn shared_goal_block_reads_only_notice_and_request_address() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        pursue(&f.state, &f.agent, "G-1").await.unwrap();
        let blocked = f
            .state
            .run_write(async |w| {
                block_goal(
                    w,
                    &f.agent,
                    at("G-1"),
                    GoalBlock {
                        on: f.person.person_id().into(),
                        needs: "Vendor login".into(),
                    },
                )
                .await
            })
            .await
            .unwrap();
        let state = shared_channel_state(f);
        let shared = read(&state, &f.agent, "G-1").await;
        let notice = serde_json::to_value(&shared.waiting[0]).unwrap();
        assert_eq!(notice.as_object().unwrap().len(), 2);
        assert!(
            notice["address"]
                .as_str()
                .unwrap()
                .ends_with(&blocked.waiting[0].expect_full().request.id.to_string())
        );
        assert_eq!(shared.health.reason, notice["say"].as_str().unwrap());
        assert!(
            !serde_json::to_string(&shared)
                .unwrap()
                .contains("Vendor login")
        );
        let listed = list_goals(&state, &f.agent, SPACE, GoalQuery::default(), page())
            .await
            .unwrap();
        assert_eq!(listed.items[0].health.reason, shared.health.reason);
        super::assert_list_waiting(&state, &f.agent, "G-1").await;
        let history = super::history::history(&state, &f.agent, Some(1)).await;
        let blocked_event = history.items[0]
            .events
            .iter()
            .find(|e| e.kind == "blocked")
            .unwrap();
        assert!(blocked_event.by.is_empty());
        assert!(!blocked_event.words.contains("Vendor login"));
        assert!(
            blocked_event
                .words
                .contains(&blocked.waiting[0].expect_full().request.id.to_string())
        );
        assert_eq!(
            blocked.waiting[0].expect_full().needs.as_deref(),
            Some("Vendor login")
        );
    })
    .await;
}

#[tokio::test]
async fn departure_clears_blocked_health() {
    for cause in ["disconnect", "archive"] {
        databases(async |f| {
            f.space().await;
            set(f, &f.person, SPACE, input()).await.unwrap();
            pursue(&f.state, &f.agent, "G-1").await.unwrap();
            let blocked = f
                .state
                .run_write(async |w| {
                    block_goal(
                        w,
                        &f.agent,
                        at("G-1"),
                        GoalBlock {
                            on: f.person.person_id().into(),
                            needs: "Vendor login".into(),
                        },
                    )
                    .await
                })
                .await
                .unwrap();
            assert_eq!(blocked.health.health, Some(GoalHealthValue::BlockedGoal));
            if cause == "archive" {
                helpers::archive_space_confirmed(&f.state, &f.person, SPACE)
                    .await
                    .unwrap();
            } else {
                super::pursuit::disconnect(f, f.agent.agent().unwrap()).await;
            }
            let goal = read(&f.state, &f.person, "G-1").await;
            assert!(goal.waiting.is_empty());
            assert_ne!(goal.health.health, Some(GoalHealthValue::BlockedGoal));
        })
        .await;
    }
}

#[tokio::test]
async fn blocked_period_preserves_named_wait_in_health_history() {
    databases(async |f| {
        f.space().await;
        let (state, clock) = clocked(f);
        let mut terms = input();
        terms.cadence = Some("daily".into());
        state
            .run_write(async |write| set_goal(write, &f.person, SPACE, terms).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        state
            .run_write(async |write| {
                block_goal(
                    write,
                    &f.agent,
                    at("G-1"),
                    GoalBlock {
                        on: f.person.person_id().into(),
                        needs: "Vendor login".into(),
                    },
                )
                .await
            })
            .await
            .unwrap();
        clock.advance(3 * 24 * 3600);
        tick(&state).await;
        let goal = read(&state, &f.person, "G-1").await;
        let period = &goal.health.history[0];
        assert_eq!(period.health, Some(GoalHealthValue::BlockedGoal));
        assert!(period.reason.contains("Vendor login"), "{}", period.reason);
        assert_eq!(period.reason, goal.health.reason);
        let shared = shared_channel_state(f);
        let goal = read(&shared, &f.agent, "G-1").await;
        assert!(
            goal.health
                .history
                .iter()
                .all(|period| { !period.reason.contains("Vendor login") })
        );
    })
    .await;
}

#[tokio::test]
async fn not_me_reopens_block_and_refreshes_goal_health() {
    databases(async |f| {
        let checks = vec![super::findings::pass_fail("The release is usable")];
        let r = super::confirming::relay_setup(f, checks, (true, false)).await;
        let blocked = r
            .state
            .run_write(async |w| {
                block_goal(
                    w,
                    &r.quill,
                    at("G-1"),
                    GoalBlock {
                        on: r.sam.person_id().into(),
                        needs: "Vendor login".into(),
                    },
                )
                .await
            })
            .await
            .unwrap();
        let key = &blocked.waiting[0].expect_full().request.key;
        let answered = r
            .state
            .run_write(async |w| {
                answer_goal(
                    w,
                    &r.juno,
                    at("G-1"),
                    GoalAnswer {
                        request: Some(key.clone()),
                        answer: "Use the team vault".into(),
                        quote: Some("Use the team vault.".into()),
                    },
                )
                .await
            })
            .await
            .unwrap();
        assert_ne!(answered.health.health, Some(GoalHealthValue::BlockedGoal));
        let request = read_person_request(&r.state, &r.sam, SPACE, key)
            .await
            .unwrap();
        let value = serde_json::to_value(request).unwrap();
        let decision = value["resolution"]["not_me"]["decision"].as_str().unwrap();
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: key,
        };
        r.state
            .run_write(async |w| {
                not_me_request(w, &r.sam, target, super::confirming::void_input(decision)).await
            })
            .await
            .unwrap();
        let reopened = read(&r.state, &r.sam, "G-1").await;
        assert_eq!(reopened.health.health, Some(GoalHealthValue::BlockedGoal));
        assert_eq!(reopened.waiting[0].expect_full().request.key, *key);
    })
    .await;
}

#[tokio::test]
async fn acknowledging_resumes_updates_and_reminds_at_promised_time() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let (state, clock) = clocked(f);
        let mut terms = input();
        terms.cadence = Some("daily".into());
        state
            .run_write(async |w| set_goal(w, &f.person, SPACE, terms).await)
            .await
            .unwrap();
        pursue(&state, &f.agent, "G-1").await.unwrap();
        arrivals(f, &f.agent).await;
        clock.advance(3 * 24 * 3600);
        let key = block_for(&state, &f.agent, &sam).await;
        tick(&state).await;
        assert!(goal_updates_due(&state, &f.agent).await.unwrap().is_empty());
        let error = acknowledge(&state, &sam, "2026-12-04T11:00:00Z", None)
            .await
            .unwrap_err();
        assert_eq!(error.problem().unwrap().code.code, "validation.failed");
        let acknowledged = acknowledge(&state, &sam, "2026-12-04T18:00:00Z", None)
            .await
            .unwrap();
        assert_eq!(
            acknowledged.health.health,
            Some(GoalHealthValue::BlockedGoal)
        );
        assert_eq!(acknowledged.waiting[0].expect_full().request.key, key);
        assert!(acknowledged.waiting[0].expect_full().seen.is_some());
        assert!(!goal_updates_due(&state, &f.agent).await.unwrap().is_empty());
        tick(&state).await;
        assert!(
            read(&state, &f.person, "G-1")
                .await
                .health
                .fired
                .iter()
                .any(|r| r.health == GoalHealthValue::UpdateMissing)
        );
        let request = read_person_request(&state, &sam, SPACE, &key)
            .await
            .unwrap();
        let mut reader = sam.clone();
        reader.channel = Some(ActorChannel::Cli);
        record_request_opening_if_needed(&state, &reader, &request, None)
            .await
            .unwrap();
        clock.advance(4 * 3600 + 1);
        assert_reminder_count(f, &state, 0).await;
        clock.advance(2 * 3600);
        assert_reminder_count(f, &state, 1).await;
        acknowledge(&state, &sam, "2026-12-05T12:00:00Z", None)
            .await
            .unwrap();
        clock.advance(24 * 3600);
        assert_reminder_count(f, &state, 1).await;
        assert_promise_passes(f, &state, &key).await;
    })
    .await;
}

#[tokio::test]
async fn handing_off_block_clears_previous_persons_promise_and_refreshes_health() {
    databases(async |f| {
        let r = relay_setup(f, input().checks, (true, false)).await;
        r.clock.advance(9 * 24 * 3600);
        tick(&r.state).await;
        let key = block_for(&r.state, &r.quill, &r.sam).await;
        acknowledge(
            &r.state,
            &r.juno,
            "2099-12-31T12:00:00Z",
            Some("I will reply by Friday."),
        )
        .await
        .unwrap();
        let missing = GoalHealthValue::UpdateMissing;
        let fired = read(&r.state, &r.sam, "G-1").await.health.fired;
        assert!(fired.iter().any(|r| r.health == missing));
        let before = read_person_request(&r.state, &r.sam, SPACE, &key)
            .await
            .unwrap();
        assert!(before.details.acknowledged.as_ref().unwrap().relayed);
        assert!(before.details.due.is_some());
        let handed = r
            .state
            .run_write(async |w| {
                hand_off_request(
                    w,
                    &r.sam,
                    PersonRequestTarget::Space {
                        space: SPACE,
                        request: &key,
                    },
                    HandOff {
                        to: f.person.person_id().into(),
                        reason: "The owner has the vendor login.".into(),
                    },
                )
                .await
            })
            .await
            .unwrap();
        let details = &handed.request.details;
        assert_eq!(details.waits_on.as_ref().unwrap().id, f.person.person_id());
        assert!(details.acknowledged.is_none());
        assert!(details.due.is_none());
        let after = read_person_request(&r.state, &f.person, SPACE, &key)
            .await
            .unwrap();
        assert!(after.details.acknowledged.is_none());
        assert!(after.details.due.is_none());
        let fired = read(&r.state, &f.person, "G-1").await.health.fired;
        assert!(!fired.iter().any(|r| r.health == missing));
    })
    .await;
}

#[tokio::test]
async fn relayed_acknowledgment_not_me_clears_only_its_current_promise() {
    databases(async |f| {
        let r = super::confirming::relay_setup(
            f,
            vec![super::findings::pass_fail("The release is usable")],
            (true, false),
        )
        .await;
        let key = block_for(&r.state, &r.quill, &r.sam).await;
        let quote = Some("I have seen it and will reply by Friday.");
        acknowledge(&r.state, &r.juno, "2099-12-31T12:00:00Z", quote)
            .await
            .unwrap();
        let request = read_person_request(&r.state, &r.sam, SPACE, &key)
            .await
            .unwrap();
        let value = serde_json::to_value(request).unwrap();
        let not_me = &value["acknowledged"]["not_me"];
        assert_eq!(not_me["mode"], "preview");
        let old = uid(not_me["decision"].as_str().unwrap());
        acknowledge(&r.state, &r.juno, "2099-12-31T13:00:00Z", quote)
            .await
            .unwrap();
        let answer = relay_answer(&r, &key).await;
        assert!(confirm_not_me(&r, &key, old).await.is_empty());
        let request = read_person_request(&r.state, &r.sam, SPACE, &key)
            .await
            .unwrap();
        let value = serde_json::to_value(request).unwrap();
        assert_eq!(value["acknowledged"]["by"], "2099-12-31T13:00:00.000Z");
        let decision = uid(value["acknowledged"]["not_me"]["decision"]
            .as_str()
            .unwrap());
        assert!(confirm_not_me(&r, &key, decision).await.is_empty());
        let request = read_person_request(&r.state, &r.sam, SPACE, &key)
            .await
            .unwrap();
        assert!(serde_json::to_value(request).unwrap()["acknowledged"].is_null());
        r.state
            .run_write(async |w| {
                not_me_request(
                    w,
                    &r.sam,
                    PersonRequestTarget::Space {
                        space: SPACE,
                        request: &key,
                    },
                    super::confirming::void_input(&answer),
                )
                .await
            })
            .await
            .unwrap();
        let reopened = read(&r.state, &r.sam, "G-1").await;
        assert_eq!(reopened.health.health, Some(GoalHealthValue::BlockedGoal));
        assert!(reopened.waiting[0].expect_full().seen.is_none());
    })
    .await;
}

async fn relay_answer(r: &RelayTeam, key: &str) -> String {
    r.state
        .run_write(async |w| {
            answer_goal(
                w,
                &r.juno,
                at("G-1"),
                GoalAnswer {
                    request: Some(key.to_owned()),
                    answer: "Use the team vault".into(),
                    quote: Some("Use the team vault.".into()),
                },
            )
            .await
        })
        .await
        .unwrap();
    let answered = read_person_request(&r.state, &r.sam, SPACE, key)
        .await
        .unwrap();
    let answered = serde_json::to_value(answered).unwrap();
    answered["resolution"]["not_me"]["decision"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_promise_passes(f: &Fixture, state: &LibraryState, key: &str) {
    change_space_member_role(state, &f.person, SPACE, "sam", SpaceRole::Viewer)
        .await
        .unwrap();
    let passed = read_person_request(state, &f.person, SPACE, key)
        .await
        .unwrap();
    assert_eq!(
        passed.details.waits_on.as_ref().unwrap().id.to_string(),
        f.person.person_id()
    );
    assert!(serde_json::to_value(passed).unwrap()["acknowledged"].is_null());
    acknowledge(state, &f.person, "2026-12-06T12:00:00Z", None)
        .await
        .unwrap();
    let notices: Vec<_> = lorebay_core::list_arrivals(state, &f.agent, None)
        .await
        .unwrap()
        .items
        .into_iter()
        .map(|item| (item.kind, item.words.unwrap_or_default()))
        .collect();
    assert!(
        notices
            .iter()
            .any(|(kind, words)| kind == "goal_acknowledged"
                && words.ends_with(&format!("has seen {key}."))),
        "{notices:?}"
    );
    assert!(
        notices
            .iter()
            .any(|(kind, words)| kind == "goal_acknowledged"
                && words.contains("Dec 6, 12:00 PM UTC"))
    );
}

async fn block_for(state: &LibraryState, agent: &Caller, person: &Caller) -> String {
    let blocked = state
        .run_write(async |w| {
            block_goal(
                w,
                agent,
                at("G-1"),
                GoalBlock {
                    on: person.person_id().into(),
                    needs: "Vendor login".into(),
                },
            )
            .await
        })
        .await
        .unwrap();
    blocked.waiting[0].expect_full().request.key.clone()
}

async fn acknowledge(
    state: &LibraryState,
    caller: &Caller,
    by: &str,
    quote: Option<&str>,
) -> Result<Goal, GoalError> {
    let input = GoalAcknowledgement {
        request: None,
        by: ApiTime::parse_utc(by).unwrap(),
        quote: quote.map(str::to_owned),
    };
    state
        .run_write(async |w| ack_goal(w, caller, at("G-1"), input).await)
        .await
}

async fn assert_reminder_count(f: &Fixture, state: &LibraryState, expected: usize) {
    let mut after = None;
    loop {
        after = state
            .run_write(async |w| add_request_reminders(w, after).await)
            .await
            .unwrap();
        if after.is_none() {
            break;
        }
    }
    let matches = |e: &lorebay_core::Event| e.kind == REQUEST_REMINDER_DUE.name;
    let events = wait_for_events(&f.database, expected, matches)
        .await
        .unwrap();
    assert_eq!(events.iter().filter(|e| matches(e)).count(), expected);
}
