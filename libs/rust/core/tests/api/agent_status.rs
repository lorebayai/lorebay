use lorebay_core::{
    ActorChannel, AgentListFactsRequest, AgentTaskSummary, Caller, CreatedTask, NewTask,
    SpaceHoldScope, TaskEnding, TaskFailureInput, TaskFinishInput, TaskReason, TaskResultDraft,
    TaskResultInput, archive_space, change_space_hold, claim_task, finish_task,
    load_agent_list_facts, plan_task, read_space, read_task_by_id, record_task_opening_if_needed,
};
use uuid::Uuid;

use super::helpers::{
    Fixture, SPACE, TestCallerResolver, new_task, org_member, target, title, with_postgres,
    with_sqlite,
};
use super::space_hold::hold_for_review;

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

/// Bob, a contributor in a space `fixture.person` owns, and Bob's agent, on CLI sign-ins.
async fn bob_and_worker(fixture: &Fixture) -> (Caller, Caller) {
    fixture.space().await;
    let resolver = TestCallerResolver::default();
    let (state, owner) = (&fixture.state, &fixture.person);
    let (mut bob, _) = org_member(state, &resolver, owner, "bob", &[SPACE]).await;
    bob.channel = Some(ActorChannel::Cli);
    let worker = fixture.agent_named(&bob, "Worker").await;
    (bob, worker)
}

async fn status_of(fixture: &Fixture, reader: &Caller, agent: &Caller) -> AgentTaskSummary {
    let id = agent.agent_id().unwrap();
    let request = AgentListFactsRequest {
        agent_ids: vec![id],
        ..Default::default()
    };
    let (_, mut facts) = load_agent_list_facts(&fixture.state, reader, async |_, _| {
        Ok::<_, anyhow::Error>(((), request))
    })
    .await
    .unwrap();
    facts.agents.remove(&id).unwrap().tasks
}

async fn failed_key(fixture: &Fixture, reader: &Caller, agent: &Caller) -> Option<String> {
    let status = status_of(fixture, reader, agent).await;
    status.failed_task.map(|task| task.key)
}

async fn finish(fixture: &Fixture, agent: &Caller, task: &CreatedTask, ending: TaskEnding) {
    let draft = TaskResultDraft::builder()
        .headline(Some("Finished".to_owned()))
        .build();
    let result = matches!(ending, TaskEnding::Done).then(|| TaskResultInput::try_new(draft));
    let input = TaskFinishInput::builder()
        .ending(ending)
        .result(result.transpose().unwrap())
        .build();
    fixture
        .state
        .run_write(async |w| finish_task(w, agent, target(task), input).await)
        .await
        .unwrap();
}

fn failed() -> TaskEnding {
    let reason = TaskReason::try_from("boom".to_owned()).unwrap();
    TaskEnding::Failed(TaskFailureInput::builder().reason(reason).build())
}

async fn fail_new_task(fixture: &Fixture, agent: &Caller, name: &str) -> CreatedTask {
    let task = new_task(&fixture.state, agent, name).await;
    finish(fixture, agent, &task, failed()).await;
    task
}

async fn open(fixture: &Fixture, reader: &Caller, task: &CreatedTask) {
    let read = read_task_by_id(&fixture.state, reader, task.task_id.expose(), None)
        .await
        .unwrap();
    record_task_opening_if_needed(&fixture.state, reader, &read, None)
        .await
        .unwrap();
}

#[tokio::test]
async fn load_agent_list_facts_names_failed_task_to_sponsor_until_sponsor_opens_it() {
    databases(async |fixture| {
        let (bob, worker) = bob_and_worker(fixture).await;
        let owner = Caller {
            channel: bob.channel,
            ..fixture.person.clone()
        };
        let task = fail_new_task(fixture, &worker, "Build index").await;

        open(fixture, &worker, &task).await;
        open(fixture, &owner, &task).await;
        assert_eq!(failed_key(fixture, &owner, &worker).await, None);
        assert_eq!(
            failed_key(fixture, &bob, &worker).await,
            Some(task.key.clone())
        );

        open(fixture, &bob, &task).await;
        assert_eq!(failed_key(fixture, &bob, &worker).await, None);
        let again = fail_new_task(fixture, &worker, "Build index again").await;
        assert_eq!(failed_key(fixture, &bob, &worker).await, Some(again.key));
        new_task(&fixture.state, &worker, "Third try").await;
        assert_eq!(failed_key(fixture, &bob, &worker).await, None);
    })
    .await;
}

#[tokio::test]
async fn load_agent_list_facts_drops_failed_task_when_space_stores_no_opening() {
    databases(async |fixture| {
        let (bob, worker) = bob_and_worker(fixture).await;
        let task = fail_new_task(fixture, &worker, "Build index").await;
        let space = read_space(&fixture.state, &bob, SPACE).await.unwrap();
        let scope = SpaceHoldScope::Space(Uuid::parse_str(&space.id).unwrap());

        hold_for_review(&fixture.state, &bob.tenant_id, scope)
            .await
            .unwrap();
        assert_eq!(failed_key(fixture, &bob, &worker).await, None);
        change_space_hold(&fixture.state, &bob.tenant_id, scope, None)
            .await
            .unwrap();
        assert_eq!(failed_key(fixture, &bob, &worker).await, Some(task.key));

        archive_space(&fixture.state, &fixture.person, SPACE, true)
            .await
            .unwrap();
        assert_eq!(failed_key(fixture, &bob, &worker).await, None);
    })
    .await;
}

/// An agent holding one task, which another agent's open task blocks.
async fn blocked_worker(fixture: &Fixture) -> (Caller, CreatedTask) {
    fixture.space().await;
    let parent = fixture.task("Close quarter").await;
    let blocker = fixture.task("Reconcile ledger").await;
    let child = NewTask::builder()
        .title(title("Send report"))
        .blocked_by(vec![blocker.key.clone()])
        .build();
    let id = parent.task_id.expose();
    let planned = fixture
        .state
        .run_write(async |w| plan_task(w, &fixture.agent, SPACE, id, child).await)
        .await
        .unwrap();
    let worker = fixture.agent_named(&fixture.agent, "Worker").await;
    fixture
        .state
        .run_write(async |w| claim_task(w, &worker, target(&planned)).await)
        .await
        .unwrap();
    (worker, blocker)
}

#[tokio::test]
async fn load_agent_list_facts_names_open_blocker_only_to_its_readers() {
    databases(async |fixture| {
        let (worker, blocker) = blocked_worker(fixture).await;
        let resolver = TestCallerResolver::default();
        let (state, owner) = (&fixture.state, &fixture.person);
        let (outsider, _) = org_member(state, &resolver, owner, "outsider", &[]).await;

        let hidden = status_of(fixture, &outsider, &worker).await;
        assert!(hidden.blocked);
        assert!(hidden.blocked_by.is_none());

        finish(fixture, &fixture.agent, &blocker, failed()).await;
        let status = status_of(fixture, owner, &worker).await;
        assert!(status.blocked);
        assert_eq!(status.blocked_by.unwrap().key, blocker.key);
    })
    .await;
}

#[tokio::test]
async fn load_agent_list_facts_marks_blocked_only_when_every_working_task_is_blocked() {
    databases(async |fixture| {
        let (worker, blocker) = blocked_worker(fixture).await;
        let owner = &fixture.person;

        let free = new_task(&fixture.state, &worker, "Tidy notes").await;
        assert!(!status_of(fixture, owner, &worker).await.blocked);
        finish(fixture, &worker, &free, TaskEnding::Done).await;
        assert!(status_of(fixture, owner, &worker).await.blocked);

        finish(fixture, &fixture.agent, &blocker, TaskEnding::Done).await;
        assert!(!status_of(fixture, owner, &worker).await.blocked);
    })
    .await;
}
