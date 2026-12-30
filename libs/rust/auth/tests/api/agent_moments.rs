use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use lorebay_auth::{AgentSignInTimers, AgentsConfig, AuthState, Config, HistoryConfig};
use lorebay_config::{Checks, DurationText};
use lorebay_core::{
    Caller, FactsReader, NewGoal, NewGoalCheck, NewKnowledgeEntry, NewSpace, PersonRequestContent,
    PersonRequestSource, PursuitTarget, TaskEnding, TaskFinishInput, TaskResultDraft,
    TaskResultInput, TaskTarget, TaskTitle, claim_task, create_space_as_owner, create_task,
    finish_task, get_space_join_prompt, moment_facts, plan_task, pursue_goal, set_goal,
    submit_person_request,
};
use lorebay_http::ApiTime;
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, aligned_now, auth_json, cli_sign_in, past_org_id, register_and_authorize,
    resolve_agent, response_json, settings, token, token_sid, wait_for_events, with_database,
};
use super::named_agents::{advance_person, connection_history, join};
use super::tokens::{exchange_code_response, run_cleanup, token_caller};

#[tokio::test]
async fn renewal_token_extends_held_claim_after_access_token_expires() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (auth, _, tool, _, agent) = joined_agent(&harness).await?;
        let session = "renewing-session";
        let caller = auth
            .library
            .select_agent(&agent, None, Some(session))
            .await?;
        let title: TaskTitle = "Held task".to_owned().try_into()?;
        let task = auth
            .library
            .run_write(async |write| create_task(write, &caller, "team", title).await)
            .await?;
        let original = task.claim.context("original claim")?;
        let access = token(&tool)?;
        let minted = auth_json(
            &auth,
            (
                Method::POST,
                "/namespaces/org-a/sign-ins/current/renewal-token",
            ),
            json!({}),
            Some(access),
            StatusCode::OK,
        )
        .await?;
        let renewal = minted["renewal_token"].as_str().context("renewal token")?;

        harness
            .clock
            .set(auth.clock.now() + Duration::from_secs(960));
        let verified = auth
            .token_verifier
            .verify(&Secret::from(access.to_owned()))
            .await?;
        assert!(verified.is_none());

        let renewed = auth_json(
            &auth,
            (
                Method::POST,
                "/namespaces/org-a/sign-ins/current/claim-renewals",
            ),
            json!({"task_id": task.task_id.expose(), "session_id": session}),
            Some(renewal),
            StatusCode::OK,
        )
        .await?;
        let lapses_at = renewed["claim"]["lapses_at"]
            .as_str()
            .context("renewed claim")?;
        assert!(DateTime::parse_from_rfc3339(lapses_at)?.timestamp_millis() > original.lapses_at);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn a_shorter_unused_limit_flags_at_half_of_it_and_disconnects_at_it() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        let config = harness.state.config.clone();
        let timers = timers_disconnecting_after(&config, "20d")?;
        let store = harness.store.clone();
        harness
            .configure_with_timers(config, timers, store, Vec::new())
            .await?;
        let (auth, mut person, tool, _, agent) = joined_agent(&harness).await?;
        let sid = token_sid(&tool)?;
        let last = auth.clock.now();
        let day = |count: u64| last + Duration::from_secs(count * 86_400);

        advance_person(&harness, &auth, &mut person, day(10)).await?;
        run_cleanup(&auth).await?;
        let unused = connection_history(&auth, &person, sid).await?;
        assert_eq!(unused["state"], "unused");
        assert_eq!(
            unused["disconnects_at"],
            json!(ApiTime(DateTime::<Utc>::from(day(20))))
        );

        advance_person(&harness, &auth, &mut person, day(20)).await?;
        assert_eq!(run_cleanup(&auth).await?.agent_sign_ins, 1);
        let refused = lorebay_auth::get_session_start(&auth, &agent, None, None, None)
            .await
            .err()
            .context("an ended sign-in")?;
        assert_eq!(
            lorebay_problem::Problem::from(refused).detail,
            "This tool went unused for 20 days, so Lorebay disconnected it. \
             Ask alice to reconnect it; nothing you do is recorded in Lorebay until then."
        );
        Ok(())
    })
    .await
}

fn timers_disconnecting_after(config: &Config, after: &str) -> Result<AgentSignInTimers> {
    let mut checks = Checks::new(Vec::new());
    let mut root = checks.root();
    let mut numbers = settings(config)?;
    let [ended, _] = HistoryConfig::default().check(&mut root.group("history"), &mut numbers);
    let written = AgentsConfig::builder()
        .disconnect_unused_after(Some(DurationText::from(after)))
        .build();
    let (timers, _) = written.check(&mut root.group("agents"), &ended, &mut numbers);
    checks.finish()?;
    Ok(timers)
}

#[tokio::test]
async fn disconnect_agent_records_effects_and_names_when_sponsor_disconnects() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (auth, person, _, _, agent) = joined_agent(&harness).await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let (working, planned) = own_agent_work(&auth, &agent).await?;
        pursued_goal(&auth, &owner, &agent).await?;
        let path = format!("/namespaces/org-a/agents/{}/disconnect", agent.agent()?);
        for _ in 0..2 {
            auth_json(
                &auth,
                (Method::POST, &path),
                json!({"confirm":true}),
                Some(token(&person)?),
                StatusCode::OK,
            )
            .await?;
        }
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "agent.disconnected"
        })
        .await?;
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(
            event.actor.as_ref().context("actor")?.person_id.to_string(),
            owner.person_id()
        );
        assert_eq!(event.recipients, [Uuid::parse_str(owner.person_id())?]);
        assert_eq!(event.metadata["reason"], "disconnected");
        assert_eq!(event.metadata["canceled_tasks"], json!([working]));
        assert_eq!(event.metadata["returned_tasks"], json!([planned]));
        assert_eq!(event.metadata["withdrawn_requests"], 1);
        assert_eq!(event.metadata["released_goals"], json!(["G-1"]));
        let reader = FactsReader::Recipient {
            account_id: Uuid::parse_str(owner.account_id.as_deref().context("account")?)?,
            person_ids: event.recipients.clone(),
        };
        let facts = moment_facts(auth.database.connection(), &reader, &[event.id])
            .await?
            .remove(&event.id)
            .context("disconnect occurrence names")?;
        assert_eq!(facts[&agent.agent_id().context("agent")?], "Moss");
        assert_eq!(facts[&Uuid::parse_str(&owner.tenant_id)?], "org-a");
        Ok(())
    })
    .await
}

async fn joined_agent(harness: &AuthHarness) -> Result<(AuthState, Value, Value, String, Caller)> {
    harness.clock.set(aligned_now()?);
    let org = past_org_id(1);
    harness.create_org(org, "org-a").await?;
    let (auth, parts) = harness.apply_org(org, "org-a", &["alice"]).await?;
    let person = cli_sign_in(&auth, "alice").await?;
    let owner = token_caller(&auth, token(&person)?, "org-a").await?;
    let space =
        create_space_as_owner(&auth.library, &owner, NewSpace::new("Team".into(), None)?).await?;
    let prompt = get_space_join_prompt(&auth.library, &owner, &space.id).await?;
    let (client, code) = register_and_authorize(&auth, token(&person)?, "Workbench").await?;
    let tool = response_json(
        exchange_code_response(&auth, &client, &code).await?,
        StatusCode::OK,
    )
    .await?;
    join(
        &auth,
        token(&tool)?,
        (&prompt.space.id, &prompt.join_code),
        "Moss",
        StatusCode::OK,
    )
    .await?;
    let agent = resolve_agent(&parts, token(&tool)?)
        .await?
        .context("joined agent")?;
    Ok((auth, person, tool, client, agent))
}

async fn pursued_goal(auth: &AuthState, owner: &Caller, agent: &Caller) -> Result<()> {
    let goal = NewGoal {
        period: None,
        offer_to: None,
        title: "Launch plan".into(),
        outcome: "The team can use the release".into(),
        constraints: None,
        checks: vec![NewGoalCheck {
            wording: Some("The release is usable".into()),
            evidence_needed: None,
            kind: None,
            target: None,
            decider: None,
        }],
        due: "2099-12-31".into(),
        cadence: None,
        budget: None,
        gates: Vec::new(),
    };
    let target = PursuitTarget {
        path_space: Some("team"),
        goal_id: "G-1",
    };
    auth.library
        .run_write(async |write| set_goal(write, owner, "team", goal).await)
        .await?;
    auth.library
        .run_write(async |write| pursue_goal(write, agent, target).await)
        .await?;
    Ok(())
}

async fn own_agent_work(auth: &AuthState, agent: &Caller) -> Result<(String, String)> {
    let state = &auth.library;
    let title: lorebay_core::TaskTitle = "Parent".to_owned().try_into()?;
    let parent = state
        .run_write(async |w| create_task(w, agent, "team", title).await)
        .await?;
    let parent_id = parent.task_id.expose();
    let title: lorebay_core::TaskTitle = "Planned assignment".to_owned().try_into()?;
    let planned = state
        .run_write(async |w| plan_task(w, agent, "team", parent_id, title).await)
        .await?;
    let target = TaskTarget {
        path_space: None,
        task_id: planned.task_id.expose(),
    };
    state
        .run_write(async |w| claim_task(w, agent, target).await)
        .await?;
    let result = TaskResultDraft::builder()
        .headline(Some("Done".into()))
        .build();
    let input = TaskFinishInput {
        spend: None,
        title: None,
        result: Some(TaskResultInput::try_new(result)?),
        review: None,
        reviewer: None,
        ending: TaskEnding::Done,
    };
    let target = TaskTarget {
        path_space: None,
        task_id: parent_id,
    };
    state
        .run_write(async |w| finish_task(w, agent, target, input).await)
        .await?;
    let title: lorebay_core::TaskTitle = "Working assignment".to_owned().try_into()?;
    let working = state
        .run_write(async |w| create_task(w, agent, "team", title).await)
        .await?;
    let entry = NewKnowledgeEntry::new(
        "pending-guide".into(),
        None,
        "Summary".into(),
        "Content".into(),
    )?;
    let request = PersonRequestContent::Create {
        entry,
        rationale: Some("Publish the guide".into()),
    };
    let source = PersonRequestSource::Space("team");
    state
        .run_write(async |w| submit_person_request(w, agent, source, request).await)
        .await?;
    Ok((working.key, planned.key))
}
