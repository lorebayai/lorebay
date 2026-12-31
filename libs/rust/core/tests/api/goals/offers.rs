use std::sync::Arc;

use uuid::Uuid;

use lorebay_core::{
    ActorChannel, Caller, Goal, GoalAccept, GoalDecline, GoalError, GoalOffer, LibraryState,
    NotMeRequestInput, PersonRequestFilters, PersonRequestTarget, RequestNotificationRead,
    RequestWords, SpaceRole, WaitingRequestFilters, accept_goal, decline_goal,
    list_person_requests, list_relayed_decisions, not_me_request, offer_goal, read_person_request,
};

use super::confirming::{confirm_not_me, relay_setup, sign_in, void_input};
use super::findings::{pass, pass_fail, record, start, team};
use super::pursuit::at;
use super::*;
use crate::helpers::{
    Gates, Pause, Records, RefuseRead, change_space_member_role, next_pid, notification_reads,
};
use crate::person_requests::{backdate, settlement_job_with};
use crate::request_reads::RequestReadExt;

pub(super) async fn offer(
    state: &LibraryState,
    caller: &Caller,
    to: &Caller,
    quote: Option<&str>,
) -> Result<Goal, GoalError> {
    let input = GoalOffer {
        to: to.person_id().into(),
        quote: quote.map(str::to_owned),
    };
    state
        .run_write(async |w| offer_goal(w, caller, at("G-1"), input).await)
        .await
}

pub(super) async fn accept(
    state: &LibraryState,
    caller: &Caller,
    quote: Option<&str>,
) -> Result<Goal, GoalError> {
    let input = GoalAccept {
        request: None,
        quote: quote.map(str::to_owned),
    };
    state
        .run_write(async |w| accept_goal(w, caller, at("G-1"), input).await)
        .await
}

#[tokio::test]
async fn accepting_offer_moves_owner_and_open_achievement() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        record(&t, &t.dana, "C-1", pass()).await;
        let offered = offer(&t.state, &f.person, &t.ana, None).await.unwrap();
        assert_eq!(offered.owner.id.to_string(), f.person.person_id());
        let ownership = offered
            .waiting
            .iter()
            .map(RequestReadExt::expect_full)
            .find(|r| r.kind == "ownership")
            .unwrap();
        let view = read_person_request(&t.state, &t.ana, SPACE, &ownership.request.key)
            .await
            .unwrap();
        let view = serde_json::to_value(view).unwrap();
        assert_eq!(view["decisions"][0]["bound"], json!({"goal":offered.id}));
        assert!(
            view["words"]["ask"]
                .as_str()
                .unwrap()
                .contains("stays the owner")
        );
        let refused = accept(&t.state, &t.sam, None).await.unwrap_err();
        assert_eq!(refused.problem().unwrap().code.code, "request.not_decider");
        let accepted = accept(&t.state, &t.ana, None).await.unwrap();
        assert_eq!(accepted.owner.id.to_string(), t.ana.person_id());
        assert_eq!(accepted.next_update_due, offered.next_update_due);
        let resolved = read_person_request(&t.state, &t.ana, SPACE, &ownership.request.key)
            .await
            .unwrap();
        let resolved = serde_json::to_value(resolved).unwrap();
        assert_eq!(resolved["resolution"]["outcome"], "Accepted");
        assert!(
            resolved["words"]["ask"]
                .as_str()
                .unwrap()
                .contains(&format!("{} stays the owner", offered.owner.name))
        );
        assert!(
            accepted
                .waiting
                .iter()
                .all(|r| r.expect_full().kind != "ownership")
        );
        assert!(
            accepted
                .waiting
                .iter()
                .map(RequestReadExt::expect_full)
                .any(|r| r.kind == "achievement" && r.waits_on.id.to_string() == t.ana.person_id())
        );
        let history = super::history::history(&t.state, &f.person, Some(1)).await;
        assert!(
            history.items[0].events.iter().any(
                |event| event.kind == "owner_changed" && event.words.contains("took over from")
            )
        );
    })
    .await;
}

#[tokio::test]
async fn declined_offer_keeps_owner_and_invalid_offers_are_refused() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let lead = member(f, "ana", SpaceRole::Admin).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        for (caller, to, code) in [
            (&sam, &viewer, "access.role_not_allowed"),
            (&f.person, &viewer, "goal.offer_not_allowed"),
            (&f.person, &f.person, "goal.offer_not_allowed"),
        ] {
            let refusal = offer(&f.state, caller, to, None).await.unwrap_err();
            assert_eq!(refusal.problem().unwrap().code.code, code);
        }
        offer(&f.state, &lead, &sam, None).await.unwrap();
        let read = read_person_request(&f.state, &sam, SPACE, "R-1")
            .await
            .unwrap();
        let read = serde_json::to_value(read).unwrap();
        assert!(
            read["words"]["ask"]
                .as_str()
                .unwrap()
                .contains("stays the owner")
        );
        let refusal = offer(&f.state, &f.person, &sam, None).await.unwrap_err();
        assert_eq!(
            refusal.problem().unwrap().code.code,
            "goal.offer_not_allowed"
        );
        let decline = GoalDecline {
            from_step_up_page: false,
            request: None,
            version: None,
            reason: "Capacity this week".into(),
            quote: None,
        };
        let refusal = f
            .state
            .run_write(async |w| decline_goal(w, &viewer, at("G-1"), decline.clone()).await)
            .await
            .unwrap_err();
        assert_eq!(refusal.problem().unwrap().code.code, "request.not_decider");
        let kept = f
            .state
            .run_write(async |w| decline_goal(w, &sam, at("G-1"), decline.clone()).await)
            .await
            .unwrap();
        assert_eq!(kept.owner.id.to_string(), f.person.person_id());
        assert!(kept.waiting.is_empty());
        f.state
            .run_write(async |w| decline_goal(w, &sam, at("G-1"), decline).await)
            .await
            .unwrap();
        assert_decline_recipients(f, &lead).await;
    })
    .await;
}

async fn assert_decline_recipients(f: &Fixture, offerer: &Caller) {
    let events = wait_for_events(&f.database, 1, |e| e.kind == "goal.offer_declined")
        .await
        .unwrap();
    let event = events
        .iter()
        .find(|e| e.kind == "goal.offer_declined")
        .unwrap();
    let offered = events.iter().find(|e| e.kind == "goal.offered").unwrap();
    assert_eq!(
        offered.refs.record.as_ref().unwrap().key.as_deref(),
        Some("G-1")
    );
    let recipients = HashSet::from_iter(event.recipients.iter().copied());
    assert_eq!(
        event.refs.record.as_ref().unwrap().key.as_deref(),
        Some("G-1")
    );
    assert_eq!(
        recipients,
        HashSet::from([uid(offerer.person_id()), uid(f.person.person_id())])
    );
}

#[tokio::test]
async fn not_me_acceptance_returns_to_longest_owner_when_previous_owner_left() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("Ready")], (false, false)).await;
        let successor = member(f, "ana", SpaceRole::Owner).await;
        offer(&r.state, &r.sam, &f.person, None).await.unwrap();
        accept(&r.state, &f.person, None).await.unwrap();
        offer(&r.state, &f.person, &r.sam, None).await.unwrap();
        accept(&r.state, &r.quill, Some("I will own this goal"))
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, "R-2").await;
        remove_space_member(
            &r.state,
            &f.person,
            SPACE,
            f.person.person_id(),
            RemovalConfirmation::Confirmed,
        )
        .await
        .unwrap();
        confirm_not_me(&r, "R-2", decision).await;
        let goal = get_goal(&r.state, &r.sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(goal.owner.id.to_string(), successor.person_id());
        let read = read_person_request(&r.state, &r.sam, SPACE, "R-2")
            .await
            .unwrap();
        let read = serde_json::to_value(read).unwrap();
        assert!(
            read["words"]["ask"]
                .as_str()
                .unwrap()
                .contains("ana stays the owner")
        );
        assert!(
            goal.waiting
                .iter()
                .map(RequestReadExt::expect_full)
                .any(|row| row.kind == "ownership"
                    && row.waits_on.id.to_string() == r.sam.person_id())
        );
    })
    .await;
}

#[tokio::test]
async fn not_me_offer_withdraws_open_offer_and_keeps_accepted_offer() {
    for accepted in [false, true] {
        databases(async |f| {
            let mut r = relay_setup(f, vec![pass_fail("Ready")], (false, false)).await;
            let records = Records::default();
            r.state = f.state_with(Gates {
                caller: Some(r.resolver.clone()),
                clock: Some(r.clock.clone()),
                records: Some(records.clone()),
                ..Gates::default()
            });
            let offered = offer(
                &r.state,
                &r.quill,
                &f.person,
                Some("Please ask them to own it"),
            )
            .await
            .unwrap();
            let decision = {
                let records = records.lock().unwrap();
                let record = records
                    .iter()
                    .flatten()
                    .rev()
                    .find(|r| r.event_kind.is_some_and(|k| k.name == "goal.offered"))
                    .unwrap();
                record.metadata["decision"]
                    .as_str()
                    .unwrap()
                    .parse::<Uuid>()
                    .unwrap()
            };
            if accepted {
                accept(&r.state, &f.person, None).await.unwrap();
            }
            confirm_not_me(&r, &offered.waiting[0].expect_full().request.key, decision).await;
            let read = get_goal(&r.state, &r.sam, SPACE, "G-1", None)
                .await
                .unwrap()
                .goal;
            assert!(read.waiting.is_empty());
            if !accepted {
                assert_taken_back_reason(&r, &offered.waiting[0].expect_full().request.key).await;
            }
            assert_eq!(
                read.owner.id.to_string(),
                if accepted {
                    f.person.person_id()
                } else {
                    r.sam.person_id()
                }
            );
        })
        .await;
    }
}

async fn assert_taken_back_reason(r: &super::confirming::RelayTeam, request: &str) {
    let read = read_person_request(&r.state, &r.sam, SPACE, request)
        .await
        .unwrap();
    assert_eq!(
        read.details.reason.as_deref(),
        Some("The person who made this offer took it back.")
    );
}

#[tokio::test]
async fn ownership_offer_passes_or_withdraws_when_recipient_becomes_viewer() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        set(f, &sam, SPACE, input()).await.unwrap();
        offer(&f.state, &sam, &dana, None).await.unwrap();
        change_space_member_role(&f.state, &f.person, SPACE, "dana", SpaceRole::Viewer)
            .await
            .unwrap();
        let passed = read_person_request(&f.state, &f.person, SPACE, "R-1")
            .await
            .unwrap();
        let passed = serde_json::to_value(passed).unwrap();
        assert_eq!(passed["waits_on"]["id"], f.person.person_id());
        let mut terms = input();
        terms.offer_to = Some(sam.person_id().into());
        set(f, &f.person, SPACE, terms).await.unwrap();
        change_space_member_role(&f.state, &f.person, SPACE, "sam", SpaceRole::Viewer)
            .await
            .unwrap();
        let withdrawn = read_person_request(&f.state, &f.person, SPACE, "R-2")
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(withdrawn).unwrap()["state"],
            "withdrawn"
        );
    })
    .await;
}

#[tokio::test]
async fn accepting_waits_for_change_to_viewer_and_refuses_it() {
    with_postgres(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        offer(&f.state, &f.person, &sam, None).await.unwrap();
        let pause = Pause::default();
        let held = f.state_with(Gates {
            before_commit: Some(pause.gate()),
            ..Gates::default()
        });
        let owner = f.person.clone();
        let changing = tokio::spawn(async move {
            change_space_member_role(&held, &owner, SPACE, "sam", SpaceRole::Viewer).await
        });
        pause.reached().await;
        let (watched, mut pid) = f.state_reporting_pid();
        let accepting = tokio::spawn(async move { accept(&watched, &sam, None).await });
        f.wait_for_lock(next_pid(&mut pid).await).await;
        pause.release();
        changing.await.unwrap().unwrap();
        assert_eq!(
            accepting
                .await
                .unwrap()
                .unwrap_err()
                .problem()
                .unwrap()
                .code
                .code,
            "goal.offer_not_allowed"
        );
    })
    .await;
}

#[tokio::test]
async fn accepting_offer_passes_pending_change_to_new_owner() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let change = serde_json::from_value(
            json!({"version":1,"rationale":"Narrow the release","title":"Smaller release"}),
        )
        .unwrap();
        let proposed = f
            .state
            .run_write(async |w| {
                lorebay_core::propose_goal_change(w, &f.agent, at("G-1"), change).await
            })
            .await
            .unwrap();
        let request = &proposed.waiting[0].expect_full().request.key;
        offer(&f.state, &f.person, &sam, None).await.unwrap();
        accept(&f.state, &sam, None).await.unwrap();
        let read = read_person_request(&f.state, &sam, SPACE, request)
            .await
            .unwrap();
        assert_eq!(
            read.details.waits_on.unwrap().id.to_string(),
            sam.person_id()
        );
        assert!(!read.details.decisions.is_empty());
        let decline = GoalDecline {
            from_step_up_page: false,
            request: None,
            version: Some(1),
            reason: "Keep the scope".into(),
            quote: None,
        };
        f.state
            .run_write(async |w| decline_goal(w, &sam, at("G-1"), decline.clone()).await)
            .await
            .unwrap();
        let error = f
            .state
            .run_write(async |w| decline_goal(w, &sam, at("G-1"), decline.clone()).await)
            .await
            .unwrap_err();
        assert_eq!(error.problem().unwrap().code.code, "goal.state_invalid");
    })
    .await;
}

#[tokio::test]
async fn not_me_acceptance_withdraws_offer_to_restored_owner() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("Ready")], (false, false)).await;
        offer(&r.state, &r.sam, &f.person, None).await.unwrap();
        accept(&r.state, &f.person, None).await.unwrap();
        offer(&r.state, &f.person, &r.sam, None).await.unwrap();
        accept(&r.state, &r.quill, Some("I will own this goal"))
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, "R-2").await;
        offer(&r.state, &r.sam, &f.person, None).await.unwrap();
        confirm_not_me(&r, "R-2", decision).await;
        let returned = get_goal(&r.state, &r.sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(returned.owner.id.to_string(), f.person.person_id());
        assert_eq!(returned.waiting.len(), 1);
        assert_eq!(
            returned.waiting[0].expect_full().waits_on.id.to_string(),
            r.sam.person_id()
        );
        let withdrawn = read_person_request(&r.state, &r.sam, SPACE, "R-3")
            .await
            .unwrap();
        assert_eq!(
            withdrawn.details.reason.as_deref(),
            Some("The person offered G-1 already owns it.")
        );
        let words = serde_json::to_value(withdrawn).unwrap()["words"]["ask"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(!words.contains("until"));
    })
    .await;
}

#[tokio::test]
async fn not_me_acceptance_keeps_taken_back_offer_withdrawn() {
    databases(async |f| {
        let mut r = relay_setup(f, vec![pass_fail("Ready")], (false, false)).await;
        let agent = super::confirming::sign_in(&r.resolver, f.agent.clone(), false);
        offer(&r.state, &r.quill, &f.person, Some("Please own this goal"))
            .await
            .unwrap();
        accept(&r.state, &agent, Some("I will own this goal"))
            .await
            .unwrap();
        let offer_decision = list_relayed_decisions(
            &r.state,
            &r.sam,
            page(),
            WaitingRequestFilters {
                kind: Some("ownership".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .items[0]
            .expect_full()
            .id;
        let target = PersonRequestTarget::Space {
            space: SPACE,
            request: "R-1",
        };
        let input: lorebay_core::NotMeRequestInput =
            serde_json::from_value(json!({"decision": offer_decision})).unwrap();
        let error = r
            .state
            .run_write(async |w| lorebay_core::not_me_request(w, &r.sam, target, input).await)
            .await
            .unwrap_err();
        let lorebay_core::PersonRequestError::ConfirmRequired { preview, .. } = error else {
            panic!("expected preview")
        };
        let preview: Vec<_> = preview.iter().map(|m| m.english()).collect();
        let input = serde_json::from_value(
            json!({"decision": offer_decision, "confirm": true, "preview": preview}),
        )
        .unwrap();
        r.state
            .run_write(async |w| lorebay_core::not_me_request(w, &r.sam, target, input).await)
            .await
            .unwrap();
        r.sam = f.person.clone();
        let answer = super::proposing::relayed_decision(&r, "R-1").await;
        let preview = confirm_not_me(&r, "R-1", answer).await;
        assert!(!preview.iter().any(|line| line.contains("reopen")));
        let read = read_person_request(&r.state, &r.sam, SPACE, "R-1")
            .await
            .unwrap();
        assert_eq!(
            read.details.reason.as_deref(),
            Some("The person who made this offer took it back.")
        );
        assert_eq!(serde_json::to_value(read).unwrap()["state"], "withdrawn");
    })
    .await;
}

#[tokio::test]
async fn decline_repeat_uses_newer_offer_after_former_owners_proposal() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        let change = serde_json::from_value(
            json!({"version":1,"rationale":"Narrow the release","title":"Smaller release"}),
        )
        .unwrap();
        f.state
            .run_write(async |w| {
                lorebay_core::propose_goal_change(w, &f.agent, at("G-1"), change).await
            })
            .await
            .unwrap();
        let mut decline = GoalDecline {
            from_step_up_page: false,
            request: None,
            version: Some(1),
            reason: "Keep the scope".into(),
            quote: None,
        };
        f.state
            .run_write(async |w| decline_goal(w, &f.person, at("G-1"), decline.clone()).await)
            .await
            .unwrap();
        let goal = get_goal(&f.state, &f.person, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal
            .id
            .to_string();
        let target = lorebay_core::CallTarget::Object(lorebay_core::TargetKind::Goal, &goal);
        lorebay_core::authorize_repeat(
            &f.state,
            &f.person,
            lorebay_core::WriteOperation::DeclineGoal,
            target,
        )
        .await
        .unwrap();
        offer(&f.state, &f.person, &sam, None).await.unwrap();
        accept(&f.state, &sam, None).await.unwrap();
        offer(&f.state, &sam, &f.person, None).await.unwrap();
        decline.version = None;
        f.state
            .run_write(async |w| decline_goal(w, &f.person, at("G-1"), decline).await)
            .await
            .unwrap();
        lorebay_core::authorize_repeat(
            &f.state,
            &f.person,
            lorebay_core::WriteOperation::DeclineGoal,
            target,
        )
        .await
        .unwrap();
    })
    .await;
}

#[tokio::test]
async fn not_me_acceptance_keeps_successor_who_already_owns_goal() {
    databases(async |f| {
        let r = relay_setup(f, vec![pass_fail("Ready")], (false, false)).await;
        change_space_member_role(&r.state, &f.person, SPACE, "sam", SpaceRole::Owner)
            .await
            .unwrap();
        offer(&r.state, &r.sam, &f.person, None).await.unwrap();
        accept(&r.state, &f.person, None).await.unwrap();
        offer(&r.state, &f.person, &r.sam, None).await.unwrap();
        let accepted = accept(&r.state, &r.quill, Some("I will own this goal"))
            .await
            .unwrap();
        let decision = super::proposing::relayed_decision(&r, "R-2").await;
        remove_space_member(
            &r.state,
            &f.person,
            SPACE,
            f.person.person_id(),
            RemovalConfirmation::Confirmed,
        )
        .await
        .unwrap();
        let preview = confirm_not_me(&r, "R-2", decision).await;
        assert!(
            !preview
                .iter()
                .any(|line| line.starts_with("Return the goal"))
        );
        let kept = get_goal(&r.state, &r.sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(kept.owner.id, accepted.owner.id);
        assert!(kept.waiting.is_empty());
    })
    .await;
}

async fn hold_declined_offer(state: &LibraryState, person: &Caller, agent: &Caller) -> String {
    let decline = GoalDecline {
        from_step_up_page: false,
        request: None,
        version: None,
        reason: "Capacity".into(),
        quote: Some("I cannot own this right now".into()),
    };
    state
        .run_write(async |w| decline_goal(w, agent, at("G-1"), decline).await)
        .await
        .unwrap();
    let web = Caller {
        channel: Some(ActorChannel::Web),
        ..person.clone()
    };
    let req = read_person_request(state, &web, SPACE, "R-1")
        .await
        .unwrap();
    let r1_id = req.details.id.clone();
    let read = serde_json::to_value(req).unwrap();
    let decision = read["resolution"]["not_me"]["decision"].as_str().unwrap();
    let hold = NotMeRequestInput {
        hold: Some(true),
        ..void_input(decision)
    };
    let target = PersonRequestTarget::Space {
        space: SPACE,
        request: "R-1",
    };
    state
        .run_write(async |w| not_me_request(w, &web, target, hold).await)
        .await
        .unwrap();
    r1_id
}

#[tokio::test]
async fn held_not_me_on_declined_offer_withdraws_when_replacement_offer_exists() {
    databases(async |f| {
        f.space().await;
        let resolver = Arc::new(TestCallerResolver::default());
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let pat = member(f, "pat", SpaceRole::Contributor).await;
        let agent = sign_in(&resolver, f.agent.clone(), false);
        let state = f.state_with(Gates {
            caller: Some(resolver),
            ..Gates::default()
        });
        set(f, &sam, SPACE, input()).await.unwrap();
        offer(&state, &sam, &f.person, None).await.unwrap();
        let r1_id = hold_declined_offer(&state, &f.person, &agent).await;
        offer(&state, &sam, &pat, None).await.unwrap();
        backdate(f, &r1_id).await.unwrap();
        let jobs = settlement_job_with(f, state.clone()).await.unwrap();
        wait_for_events(&f.database, 1, |e| e.kind == "request.decision_voided")
            .await
            .unwrap();
        jobs.stop().await;
        let superseded = read_person_request(&state, &sam, SPACE, "R-1")
            .await
            .unwrap();
        assert_eq!(
            superseded.details.reason.as_deref(),
            Some("Another offer or a later ownership change supersedes this offer.")
        );
        assert_eq!(
            serde_json::to_value(superseded).unwrap()["state"],
            "withdrawn"
        );
        let goal = get_goal(&state, &sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal;
        assert_eq!(goal.waiting.len(), 1);
        assert_eq!(
            goal.waiting[0].expect_full().waits_on.id.to_string(),
            pat.person_id()
        );
    })
    .await;
}

#[tokio::test]
async fn relayed_offer_and_acceptance_require_goal_read_access() {
    databases(async |f| {
        let r = relay_setup(f, input().checks, (true, false)).await;
        let agent = sign_in(&r.resolver, f.agent.clone(), false);
        offer(&r.state, &r.quill, &f.person, Some("Please own G-1"))
            .await
            .unwrap();
        accept(&r.state, &agent, Some("I will own G-1"))
            .await
            .unwrap();
        let filters = WaitingRequestFilters {
            kind: Some("ownership".into()),
            ..Default::default()
        };
        let refused = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_goal",
                space_id: None,
            })),
            ..Gates::default()
        });
        for person in [&r.sam, &f.person] {
            let result = list_relayed_decisions(&refused, person, page(), filters.clone())
                .await
                .unwrap();
            assert_eq!(result.total, 0);
            assert!(result.items.is_empty());
        }
        let shown = list_relayed_decisions(&r.state, &r.sam, page(), filters)
            .await
            .unwrap();
        assert_eq!(
            shown.items[0].expect_full().relay.attribution.as_deref(),
            Some("relayed by Quill, working on G-1")
        );
    })
    .await;
}

fn ownership_ask(words: &Option<RequestWords>) -> Option<&str> {
    match words {
        Some(RequestWords::Ownership { ask, .. }) => Some(ask),
        _ => None,
    }
}

fn assert_hidden_ownership_ask(ask: &str, key: &str, title: &str) {
    assert!(ask.contains(key) && !ask.contains(title), "{ask}");
    assert!(!ask.contains("stays the owner"), "{ask}");
}

#[tokio::test]
async fn hidden_goal_ownership_offer_uses_key_only_for_open_and_withdrawn() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        set(f, &sam, SPACE, input()).await.unwrap();
        let title = get_goal(&f.state, &sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal
            .title;
        offer(&f.state, &sam, &dana, None).await.unwrap();
        let refused = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_goal",
                space_id: None,
            })),
            ..Gates::default()
        });
        let open = read_person_request(&refused, &f.person, SPACE, "R-1")
            .await
            .unwrap();
        let open_ask = ownership_ask(&open.details.words).unwrap();
        assert_hidden_ownership_ask(open_ask, "G-1", &title);
        let list = list_person_requests(
            &refused,
            &f.person,
            SPACE,
            page(),
            PersonRequestFilters::new(None, None).unwrap(),
        )
        .await
        .unwrap();
        let list_open = list
            .items
            .iter()
            .find(|r| r.key.as_deref() == Some("R-1"))
            .unwrap();
        assert_eq!(ownership_ask(&list_open.words), Some(open_ask));
        let mut terms = input();
        terms.offer_to = Some(sam.person_id().into());
        set(f, &f.person, SPACE, terms).await.unwrap();
        change_space_member_role(&f.state, &f.person, SPACE, "sam", SpaceRole::Viewer)
            .await
            .unwrap();
        let withdrawn = read_person_request(&refused, &f.person, SPACE, "R-2")
            .await
            .unwrap();
        assert_hidden_ownership_ask(
            ownership_ask(&withdrawn.details.words).unwrap(),
            "G-2",
            &title,
        );
    })
    .await;
}

#[tokio::test]
async fn hidden_goal_ownership_reminder_uses_key_only() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        set(f, &sam, SPACE, input()).await.unwrap();
        let title = get_goal(&f.state, &sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal
            .title;
        offer(&f.state, &sam, &dana, None).await.unwrap();
        let open = read_person_request(&f.state, &dana, SPACE, "R-1")
            .await
            .unwrap();
        let request_id: Uuid = open.details.id.parse().unwrap();
        let refused = RefuseRead {
            operation: "get_goal",
            space_id: None,
        };
        let mut reads = notification_reads(f, (&refused, &dana), &[request_id])
            .await
            .unwrap();
        let Some(RequestNotificationRead::Open(facts)) = reads.remove(&request_id) else {
            panic!("expected open reminder facts");
        };
        assert_eq!(facts.target_key.as_deref(), Some("G-1"));
        assert_eq!(facts.target_title, None);
        assert_hidden_ownership_ask(&facts.words, "G-1", &title);
    })
    .await;
}

#[tokio::test]
async fn hidden_goal_ownership_offer_not_matched_by_title() {
    databases(async |f| {
        f.space().await;
        let sam = member(f, "sam", SpaceRole::Contributor).await;
        let dana = member(f, "dana", SpaceRole::Contributor).await;
        set(f, &sam, SPACE, input()).await.unwrap();
        let title = get_goal(&f.state, &sam, SPACE, "G-1", None)
            .await
            .unwrap()
            .goal
            .title;
        offer(&f.state, &sam, &dana, None).await.unwrap();
        let refused = f.state_with(Gates {
            caller_policy: Some(Arc::new(RefuseRead {
                operation: "get_goal",
                space_id: None,
            })),
            ..Gates::default()
        });
        let found = list_person_requests(
            &refused,
            &dana,
            SPACE,
            page(),
            PersonRequestFilters::new(None, Some(title)).unwrap(),
        )
        .await
        .unwrap();
        assert!(found.items.is_empty(), "{:?}", found.items);
    })
    .await;
}
