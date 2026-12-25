use lorebay_core::{Caller, Goal, GoalError, LibraryState, NewFinding, SpaceRole, join_goal};

use super::findings::{
    Team, check, goal, pass, pass_fail, reading, record, start, team, try_record,
};
use super::pursuit::{arrivals, assert_refused, at, drop_key, pursue, release};
use super::*;

const NOT_JOINED: &str = "Join G-1 as verifying before you record a finding on it.";

async fn join(state: &LibraryState, caller: &Caller, key: &str) -> Result<Goal, GoalError> {
    state
        .run_write(async |write| join_goal(write, caller, at(key)).await)
        .await
}

fn verifying(goal: &Goal) -> Vec<(uuid::Uuid, uuid::Uuid)> {
    goal.verifiers
        .iter()
        .map(|row| (row.agent.id, row.sponsor.id))
        .collect()
}

#[tokio::test]
async fn join_goal_lists_verifying_agents_and_keeps_roles_apart() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let scout = f.agent_named(&t.dana, "Scout").await;
        let before = goal(f, &t).await.revision;
        let joined = join(&t.state, &scout, "G-1").await.unwrap();
        let listed = [(uid(scout.agent().unwrap()), uid(t.dana.person_id()))];
        assert_eq!(verifying(&joined), listed);
        assert!(joined.revision > before);
        let again = join(&t.state, &scout, "G-1").await.unwrap();
        assert_eq!(again.revision, joined.revision);
        assert_eq!(verifying(&again), listed);
        assert_refused(
            join(&t.state, &t.quill, "G-1").await,
            "goal.role_held",
            "You pursue G-1, so you can't verify it too.",
        );
        assert_refused(
            pursue(&t.state, &scout, "G-1").await,
            "goal.role_held",
            "You verify G-1, so you can't pursue it too.",
        );
        assert_refused(
            join(&t.state, &t.dana, "G-1").await,
            "access.role_not_allowed",
            "Only agents join a goal as verifying. Ask your agent to verify G-1.",
        );
        drop_key(&t.state, &f.person, "G-1").await;
        assert_refused(
            join(&t.state, &scout, "G-1").await,
            "goal.state_invalid",
            "G-1 is dropped, so no agent can verify it.",
        );
        wait_for_events(&f.database, 1, |event| event.kind == "goal.verifier_joined")
            .await
            .unwrap();
    })
    .await;
}

#[tokio::test]
async fn add_finding_counts_an_agents_pass_only_outside_the_pursuers_party() {
    databases(async |f| {
        let t = team(f).await;
        let checks = ["One", "Two", "Three", "Four"].map(pass_fail).to_vec();
        start(f, &t, checks).await;
        release(&t.state, &t.quill, "G-1", "Taking turns")
            .await
            .unwrap();
        let wren = f.agent_named(&t.ana, "Wren").await;
        pursue(&t.state, &wren, "G-1").await.unwrap();
        release(&t.state, &wren, "G-1", "Taking turns")
            .await
            .unwrap();
        pursue(&t.state, &t.quill, "G-1").await.unwrap();
        let scout = f.agent_named(&t.dana, "Scout").await;
        let harbor = f.agent_named(&t.sam, "Harbor").await;
        assert_refused(
            try_record(&t, &scout, "C-1", pass()).await,
            "goal.not_joined",
            NOT_JOINED,
        );
        for agent in [&scout, &harbor, &wren] {
            join(&t.state, agent, "G-1").await.unwrap();
        }
        assert_party_findings(&t, [&scout, &wren, &harbor]).await;
    })
    .await;
}

async fn assert_party_findings(t: &Team, [scout, wren, harbor]: [&Caller; 3]) {
    let bare = NewFinding {
        evidence: None,
        ..pass()
    };
    for (agent, check, input, independent, state, say) in [
        (
            scout,
            "C-1",
            pass(),
            true,
            "passed",
            "Recorded: C-1 passed. Scout checked this · Dec 1",
        ),
        (
            wren,
            "C-2",
            pass(),
            false,
            "claimed_pass",
            "Recorded: Wren says C-2 passes. Wren worked on G-1 earlier, so it counts once someone else checks it.",
        ),
        (
            harbor,
            "C-3",
            pass(),
            false,
            "claimed_pass",
            "Recorded: Harbor says C-3 passes. sam runs Harbor and Quill, so it counts once someone else checks it.",
        ),
        (
            scout,
            "C-4",
            bare,
            true,
            "not_checked",
            "Recorded: Scout says C-4 passes, with no evidence linked, so it counts as no pass. C-4 needs a link.",
        ),
    ] {
        let recorded = record(t, agent, check, input).await;
        assert_eq!(recorded.say, say);
        assert_eq!(recorded.finding.independent, independent);
        assert_eq!(recorded.check.state, state);
    }
}

#[tokio::test]
async fn add_finding_reads_a_verifiers_unevidenced_result_as_a_claim() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Usable"), target_check(None)]).await;
        let scout = f.agent_named(&t.dana, "Scout").await;
        join(&t.state, &scout, "G-1").await.unwrap();
        for (check, input, words) in [
            ("C-1", pass(), "Scout says it passes · no evidence linked"),
            (
                "C-2",
                reading(130.0),
                "Scout reports 130 ms · at most 120 ms · no evidence linked",
            ),
        ] {
            let bare = NewFinding {
                evidence: None,
                ..input
            };
            assert_eq!(record(&t, &scout, check, bare).await.finding.words, words);
        }
        let measured = record(&t, &scout, "C-2", reading(118.0)).await;
        assert_eq!(
            measured.say,
            "Recorded: C-2 passed. 118 ms · at most 120 ms · Scout checked this · Dec 1"
        );
    })
    .await;
}

#[tokio::test]
async fn verifiers_lists_only_agents_that_can_still_write() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("The release is usable")]).await;
        let scout = f.agent_named(&t.dana, "Scout").await;
        join(&t.state, &scout, "G-1").await.unwrap();
        record(&t, &scout, "C-1", pass()).await;
        change_space_member_role(&f.state, &f.person, SPACE, "dana", SpaceRole::Viewer)
            .await
            .unwrap();
        assert!(goal(f, &t).await.verifiers.is_empty());
        assert_eq!(check(f, &t, 1).await.state, "passed");
    })
    .await;
}

#[tokio::test]
async fn add_finding_names_the_agent_that_flipped_a_check() {
    databases(async |f| {
        let t = team(f).await;
        start(f, &t, vec![pass_fail("Usable"), pass_fail("Priced")]).await;
        // The first read opens Quill's session, so later notices reach it.
        assert!(arrivals(f, &t.quill).await.is_empty());
        let scout = f.agent_named(&t.dana, "Scout").await;
        let harbor = f.agent_named(&t.sam, "Harbor").await;
        for (agent, check) in [(&scout, "C-1"), (&harbor, "C-2")] {
            join(&t.state, agent, "G-1").await.unwrap();
            record(&t, agent, check, pass()).await;
        }
        let told = [
            "C-1 of G-1 passed · dana's Scout checked this · Dec 1",
            "C-2 of G-1 has a claimed pass · Harbor says it passes · Dec 1",
        ]
        .map(|words| ("check_flipped".to_owned(), words.to_owned()));
        assert_eq!(arrivals(f, &t.quill).await, told);
    })
    .await;
}
