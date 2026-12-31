use lorebay_core::{AskedRequest, LibraryState, PersonRequestError, ask_goal_sponsor};

use super::health::{current, has_reason, tick};

use super::*;

#[tokio::test]
async fn goal_sponsor_question_waits_until_first_due_and_clears_on_answer() {
    databases(async |f| {
        let (state, clock) = super::health::rules_goal(f, "2026-12-31", "daily").await;
        let bob = member(f, "bob", SpaceRole::Contributor).await;
        let agent = f.agent.agent().unwrap();
        let asked = ask(&state, &bob, agent, "G-1").await.unwrap();
        assert!(asked.request.from_task_id.is_none());
        assert!(asked.address.unwrap().ends_with("/goals/G-1"));
        let read = get_goal(&state, &bob, SPACE, "G-1", None).await.unwrap();
        assert_eq!(read.work.questions.len(), 1);
        assert_eq!(
            asked
                .request
                .details
                .target
                .as_ref()
                .unwrap()
                .key
                .as_deref(),
            Some("G-1")
        );
        clock.advance(4 * 3600 + 1);
        tick(&state).await;
        let goal = current(&state, &bob, "G-1").await;
        assert!(goal.health.health.is_none());
        assert!(has_reason(&goal, "R-1 waiting"));
        clock.advance(32 * 3600);
        tick(&state).await;
        let goal = current(&state, &bob, "G-1").await;
        assert_eq!(
            goal.health.health,
            Some(lorebay_core::GoalHealthValue::AtRisk)
        );
        assert!(has_reason(&goal, "R-1 waiting"));
        let answer = serde_json::from_value(json!({"text":"Use the reviewed route"})).unwrap();
        state
            .run_write(async |w| {
                lorebay_core::answer_request(w, &f.person, SPACE, "R-1", answer).await
            })
            .await
            .unwrap();
        let goal = current(&state, &bob, "G-1").await;
        assert!(!has_reason(&goal, "R-1 waiting"));
    })
    .await;
}

#[tokio::test]
async fn goal_sponsor_question_refuses_viewer_sponsor_agent_and_unrelated_agent() {
    databases(async |f| {
        f.space().await;
        set(f, &f.person, SPACE, input()).await.unwrap();
        super::pursuit::pursue(&f.state, &f.agent, "G-1")
            .await
            .unwrap();
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let bob = member(f, "bob", SpaceRole::Contributor).await;
        let agent = f.agent.agent().unwrap();
        for (caller, code) in [
            (&viewer, "access.role_not_allowed"),
            (&f.person, "access.role_not_allowed"),
            (&f.agent, "caller.person_only"),
        ] {
            let refused = ask(&f.state, caller, agent, "G-1").await.unwrap_err();
            assert_eq!(refused.code(), code);
        }
        set(f, &f.person, SPACE, input()).await.unwrap();
        let refused = ask(&f.state, &bob, agent, "G-2").await.unwrap_err();
        assert!(matches!(
            refused,
            PersonRequestError::Validation { field: "agent", .. }
        ));
    })
    .await;
}

async fn ask(
    state: &LibraryState,
    caller: &Caller,
    agent: &str,
    goal: &str,
) -> Result<AskedRequest, PersonRequestError> {
    state
        .run_write(async |w| {
            ask_goal_sponsor(
                w,
                caller,
                SPACE,
                goal,
                (agent, "Which release route?".into()),
            )
            .await
        })
        .await
}
