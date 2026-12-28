use lorebay_core::{GoalAnswer, GoalBlock, GoalHealthValue, answer_goal, block_goal};

use super::pursuit::{arrivals, at, pursue};
use super::*;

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
        let request = &blocked.waiting[0];
        assert_eq!(request.waits_on.id, uid(sam.person_id()));
        assert_eq!(request.needs.as_deref(), Some("Vendor login"));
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
    })
    .await;
}
