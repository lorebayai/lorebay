use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::{DateTime, Utc};
use lorebay_auth::{AgentSignInTimers, AgentsConfig, AuthState, Config, HistoryConfig};
use lorebay_config::{Checks, DurationText};
use lorebay_core::{
    ActorChannel, Caller, FactsReader, NewGoal, NewGoalCheck, NewKnowledgeEntry, NewSpace,
    PersonRequestContent, PersonRequestSource, Position, PursuitTarget, TaskEnding,
    TaskFinishInput, TaskResultDraft, TaskResultInput, TaskTarget, TaskTitle, claim_task,
    create_space_as_owner, create_task, finish_task, get_space_join_prompt, moment_facts,
    plan_task, pursue_goal, read_events, set_goal, submit_person_request,
};
use lorebay_http::ApiTime;
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{
    AuthHarness, OAUTH_REDIRECT, aligned_now, auth_json, cli_sign_in, past_org_id,
    register_and_authorize, register_and_authorize_with, resolve_agent, response_json, settings,
    token, token_sid, wait_for_events, with_database,
};
use super::named_agents::{
    advance_person, connection_history, exchanged_run, join, join_agent_id, seed_org_admin,
    team_prompt,
};
use super::tokens::{exchange_code_response, refresh_oauth_response, run_cleanup, token_caller};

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
async fn mark_sign_in_unused_records_one_moment_for_sponsor() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (auth, mut person, tool, _, agent) = joined_agent(&harness).await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        let sid = token_sid(&tool)?;
        let last = auth.clock.now();
        let unused_at = last + Duration::from_secs(45 * 86_400);
        advance_person(&harness, &auth, &mut person, unused_at).await?;
        run_cleanup(&auth).await?;
        run_cleanup(&auth).await?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "agent_sign_in.unused"
        })
        .await?;
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert!(event.actor.is_none());
        assert_eq!(event.recipients, [Uuid::parse_str(owner.person_id())?]);
        assert_eq!(event.tenant_id, Some(Uuid::parse_str(&owner.tenant_id)?));
        let record = event.refs.record.as_ref().context("sign-in reference")?;
        assert_eq!((&*record.kind, record.id), ("agent_sign_in", sid));
        assert_eq!(event.metadata["agents"], json!([agent.agent_id()]));
        assert_eq!(event.metadata.get("tool"), Some(&Value::Null));
        assert_eq!(
            event.metadata["disconnects_at"],
            json!(ApiTime(DateTime::<Utc>::from(
                last + Duration::from_secs(90 * 86_400)
            )))
        );
        let reader = FactsReader::Recipient {
            account_id: Uuid::parse_str(owner.account_id.as_deref().context("account")?)?,
            person_ids: event.recipients.clone(),
        };
        let facts = moment_facts(auth.database.connection(), &reader, &[event.id])
            .await?
            .remove(&event.id)
            .context("unused occurrence names")?;
        assert_eq!(facts[&sid], "Workbench");
        assert_eq!(facts[&agent.agent_id().context("agent")?], "Moss");
        assert_eq!(facts[&Uuid::parse_str(&owner.tenant_id)?], "org-a");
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
async fn sign_in_notices_name_unattended_run() -> Result<()> {
    with_database(async |db| {
        let mut harness = AuthHarness::new(db).await?;
        harness.sign_in.fresh_for = Some("15m".into());
        let config = harness.state.config.clone();
        let store = harness.store.clone();
        harness.configure(config, store, Vec::new()).await?;
        harness.clock.set(aligned_now()?);
        let org = past_org_id(1);
        harness.create_org(org, "org-a").await?;
        let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
        let mut person = cli_sign_in(&auth, "alice").await?;
        let (client, code) = register_and_authorize(&auth, token(&person)?, "Claude Code").await?;
        let response = exchange_code_response(&auth, &client, &code).await?;
        let tool = response_json(response, StatusCode::OK).await?;
        join_agent_id(&auth, &team_prompt(&auth, &person).await?, &tool, "Moss").await?;
        let (_, run) = exchanged_run(&auth, ("org-a", &client), json!({})).await?;
        let run = Uuid::parse_str(&run)?;
        let unused_at = auth.clock.now() + Duration::from_secs(45 * 86_400);
        advance_person(&harness, &auth, &mut person, unused_at).await?;
        run_cleanup(&auth).await?;

        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        for kind in ["agent_sign_in.created", "agent_sign_in.unused"] {
            let events =
                wait_for_events(auth.database.connection(), 2, |event| event.kind == kind).await?;
            let event = events
                .iter()
                .find(|event| {
                    event
                        .refs
                        .record
                        .as_ref()
                        .is_some_and(|sign_in| sign_in.id == run)
                })
                .context(kind)?;
            let reader = FactsReader::Recipient {
                account_id: Uuid::parse_str(owner.account_id.as_deref().context("account")?)?,
                person_ids: event.recipients.clone(),
            };
            let facts = moment_facts(auth.database.connection(), &reader, &[event.id]).await?;
            assert_eq!(
                facts[&event.id][&run], "Claude Code (unattended run)",
                "{kind}"
            );
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn mark_sign_in_unused_records_only_known_tool_codes() -> Result<()> {
    for (software_id, expected) in [
        ("acme-custom-workbench", Value::Null),
        ("claude-code", json!("claude-code")),
    ] {
        with_database(async |db| {
            let harness = AuthHarness::new(db).await?;
            harness.clock.set(aligned_now()?);
            let org = past_org_id(1);
            harness.create_org(org, "org-a").await?;
            let (auth, _) = harness.apply_org(org, "org-a", &["alice"]).await?;
            let mut person = cli_sign_in(&auth, "alice").await?;
            let (client, code) = register_and_authorize_with(
                &auth,
                token(&person)?,
                json!({"client_name":"Workbench", "software_id":software_id,
                    "redirect_uris":[OAUTH_REDIRECT], "token_endpoint_auth_method":"none"}),
            )
            .await?;
            let tool = response_json(
                exchange_code_response(&auth, &client, &code).await?,
                StatusCode::OK,
            )
            .await?;
            let unused_at = auth.clock.now() + Duration::from_secs(45 * 86_400);
            advance_person(&harness, &auth, &mut person, unused_at).await?;
            run_cleanup(&auth).await?;
            let events = wait_for_events(auth.database.connection(), 1, |event| {
                event.kind == "agent_sign_in.unused"
            })
            .await?;
            assert_eq!(events.len(), 1);
            assert_eq!(
                events[0].refs.record.as_ref().context("sign-in")?.id,
                token_sid(&tool)?
            );
            assert_eq!(events[0].metadata.get("tool"), Some(&expected));
            Ok(())
        })
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn mark_sign_in_unused_records_again_after_call_clears_it() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (auth, mut person, tool, client, _) = joined_agent(&harness).await?;
        let sid = token_sid(&tool)?;
        let start = auth.clock.now();
        let unused_at = start + Duration::from_secs(45 * 86_400);
        advance_person(&harness, &auth, &mut person, unused_at).await?;
        run_cleanup(&auth).await?;
        let first = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "agent_sign_in.unused"
        })
        .await?;
        let before_call =
            read_events(auth.database.connection(), Position::default(), 1000).await?;
        harness.clock.set(auth.clock.now() + Duration::from_secs(1));
        let called = auth.clock.now();
        response_json(
            refresh_oauth_response(
                &auth,
                &client,
                tool["refresh_token"].as_str().context("refresh")?,
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        run_cleanup(&auth).await?;
        let after_call = read_events(auth.database.connection(), Position::default(), 1000).await?;
        assert_eq!(after_call.len(), before_call.len());
        let unused_at = called + Duration::from_secs(45 * 86_400);
        advance_person(&harness, &auth, &mut person, unused_at).await?;
        run_cleanup(&auth).await?;
        let events = wait_for_events(auth.database.connection(), 2, |event| {
            event.kind == "agent_sign_in.unused"
        })
        .await?;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, first[0].id);
        for event in &events {
            assert_eq!(event.refs.record.as_ref().context("sign-in")?.id, sid);
        }
        assert_eq!(
            events[1].metadata["disconnects_at"],
            json!(ApiTime(DateTime::<Utc>::from(
                called + Duration::from_secs(90 * 86_400)
            )))
        );
        assert!(
            events[1].metadata["disconnects_at"].as_str()
                > events[0].metadata["disconnects_at"].as_str()
        );
        Ok(())
    })
    .await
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

#[tokio::test]
async fn disconnect_agent_omits_effect_keys_when_no_work_exists() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (auth, person, _, _, agent) = joined_agent(&harness).await?;
        let path = format!("/namespaces/org-a/agents/{}/disconnect", agent.agent()?);
        auth_json(
            &auth,
            (Method::POST, &path),
            json!({"confirm":true}),
            Some(token(&person)?),
            StatusCode::OK,
        )
        .await?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "agent.disconnected"
        })
        .await?;
        assert_eq!(events.len(), 1);
        for key in [
            "canceled_tasks",
            "returned_tasks",
            "withdrawn_requests",
            "released_goals",
        ] {
            assert!(!events[0].metadata.contains_key(key), "{key}");
        }
        let endings = wait_for_events(auth.database.connection(), 2, |event| {
            ["agent.disconnected", "agent_sign_in.disconnected"].contains(&event.kind.as_str())
        })
        .await?;
        for event in &endings {
            let actor = event.actor.as_ref().context("ending actor")?;
            assert_eq!(actor.channel, ActorChannel::Cli, "{}", event.kind);
        }
        Ok(())
    })
    .await
}

#[tokio::test]
async fn disconnect_agent_omits_effect_keys_when_other_person_ends_active_work() -> Result<()> {
    with_database(async |db| {
        let harness = AuthHarness::new(db).await?;
        let (auth, person, _, _, agent) = joined_agent(&harness).await?;
        own_agent_work(&auth, &agent).await?;
        let owner = token_caller(&auth, token(&person)?, "org-a").await?;
        pursued_goal(&auth, &owner, &agent).await?;
        let (auth, _) = harness
            .apply_org(
                Uuid::parse_str(&agent.tenant_id)?,
                "org-a",
                &["alice", "bob"],
            )
            .await?;
        let bob = cli_sign_in(&auth, "bob").await?;
        let actor = token_caller(&auth, token(&bob)?, "org-a").await?;
        seed_org_admin(&harness, actor.person_id()).await?;
        let path = format!("/namespaces/org-a/agents/{}/disconnect", agent.agent()?);
        auth_json(
            &auth,
            (Method::POST, &path),
            json!({"confirm":true, "sponsor":"alice"}),
            Some(token(&bob)?),
            StatusCode::OK,
        )
        .await?;
        let events = wait_for_events(auth.database.connection(), 1, |event| {
            event.kind == "agent.disconnected"
        })
        .await?;
        assert_eq!(events.len(), 1);
        let event = &events[0];
        assert_eq!(
            event.actor.as_ref().context("actor")?.person_id.to_string(),
            actor.person_id()
        );
        assert_eq!(event.recipients, [Uuid::parse_str(agent.person_id())?]);
        assert_ne!(event.recipients, [Uuid::parse_str(actor.person_id())?]);
        for key in [
            "canceled_tasks",
            "returned_tasks",
            "withdrawn_requests",
            "released_goals",
        ] {
            assert!(!event.metadata.contains_key(key), "{key}");
        }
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
