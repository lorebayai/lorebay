use lorebay_core::{
    ActorChannel, AgentListFactsRequest, AgentPromptError, AgentPromptInput, AgentTaskSummary,
    Caller, CreatedTask, NewTask, PromptKind, SpaceChanges, TaskEnding, TaskFailureInput,
    TaskFinishInput, TaskReason, TaskResultDraft, TaskResultInput, change_space, claim_task,
    finish_task, load_agent_list_facts, plan_task, read_agent_prompt_transaction, read_task_by_id,
    record_task_opening_if_needed,
};

use super::helpers::{
    Fixture, SPACE, TestCallerResolver, new_task, org_member, target, title, with_postgres,
    with_sqlite,
};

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

#[tokio::test]
async fn read_agent_prompt_uses_current_space_slug_for_failed_task() {
    databases(async |fixture| {
        let (bob, worker) = bob_and_worker(fixture).await;
        let task = fail_new_task(fixture, &worker, "Build index").await;
        let check_prompts = async |slug: &str| {
            for kind in [PromptKind::FollowUp, PromptKind::Retry] {
                let input = AgentPromptInput::builder()
                    .agent_id(worker.agent_id().unwrap())
                    .agent_name("Worker")
                    .kind(kind)
                    .task((kind == PromptKind::Retry).then(|| task.task_id.expose().to_owned()))
                    .new_name(None)
                    .name_taken(false)
                    .build();
                let prompt = read_agent_prompt_transaction(&fixture.state, &bob, async |_| {
                    Ok::<_, AgentPromptError>(input)
                })
                .await
                .unwrap();
                assert!(
                    prompt.contains(&format!(" in {slug} linked to {}", task.key)),
                    "{kind:?}: {prompt}"
                );
                if kind == PromptKind::Retry {
                    assert!(
                        prompt.starts_with(&format!("Retry {} in {slug}.", task.key)),
                        "{prompt}"
                    );
                }
            }
        };

        check_prompts(SPACE).await;
        let renamed = "research-ops";
        let changes = SpaceChanges::new(None, None, Some(renamed.to_owned()), None, None).unwrap();
        fixture
            .state
            .run_write(async |write| change_space(write, &fixture.person, SPACE, changes).await)
            .await
            .unwrap();
        check_prompts(renamed).await;
    })
    .await;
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
