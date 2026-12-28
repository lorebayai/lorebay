use std::collections::HashSet;

mod attached_files;
mod bearings;
mod changes;
mod confirming;
mod departure;
mod findings;
mod health;
pub(crate) use health::tick as tick_goal_health;
mod plans;
mod proposed_changes;
mod proposing;
mod pursuit;
mod rounds;
mod spend;
mod tasks;
mod updates;
mod verifying;

use lorebay_core::{
    Caller, Goal, GoalCheckKind, GoalDirection, GoalError, GoalQuery, GoalState, InboxRecordFact,
    InboxRecordRef, NewGoal, NewGoalBudget, NewGoalCheck, NewGoalGate, NewGoalTarget,
    NotificationObjectKind, NotificationReadCandidate, NotificationReadDecision, PageOptions,
    RemovalConfirmation, SpaceRole, SpaceRoleCapInput, TenantKind, add_space_member, archive_space,
    change_space_role_cap, get_goal, inbox_scope, list_goals, list_namespace_goals,
    read_inbox_record, read_notifications_in, remove_person, remove_space_member, restore_space,
    set_goal,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockType, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{Value, json};

use super::helpers::{
    Fixture, SPACE, TestCallerResolver, change_space_member_role, new_space, org_member, page, uid,
    wait_for_database_lock_waiters, wait_for_events, with_postgres, with_sqlite,
};
use super::isolation::other_tenant;

async fn databases(run: impl AsyncFn(&Fixture)) {
    with_postgres(async |fixture| run(fixture).await).await;
    with_sqlite(async |fixture, _| run(fixture).await).await;
}

pub(crate) fn input() -> NewGoal {
    NewGoal {
        title: "Launch plan".into(),
        outcome: "The team can use the release".into(),
        constraints: None,
        checks: vec![NewGoalCheck {
            wording: Some("The release is usable".into()),
            evidence_needed: Some(String::new()),
            kind: None,
            target: None,
            decider: None,
        }],
        due: "2099-12-31".into(),
        cadence: None,
        budget: None,
        gates: Vec::new(),
    }
}

fn judgment_goal(id: &str) -> NewGoal {
    let mut value = input();
    value.checks[0].kind = Some(GoalCheckKind::Judgment);
    value.checks[0].decider = Some(id.into());
    value
}

async fn set(
    fixture: &Fixture,
    caller: &Caller,
    space: &str,
    input: NewGoal,
) -> Result<Goal, GoalError> {
    fixture
        .state
        .run_write(async |write| set_goal(write, caller, space, input).await)
        .await
}

async fn member(fixture: &Fixture, name: &str, role: SpaceRole) -> Caller {
    let (person, _) = org_member(
        &fixture.state,
        &TestCallerResolver::default(),
        &fixture.person,
        name,
        &[],
    )
    .await;
    add_space_member(&fixture.state, &fixture.person, SPACE, name, role)
        .await
        .unwrap();
    person
}

#[tokio::test]
async fn set_goal_makes_active_goal_at_terms_v1_owned_by_caller() {
    databases(async |f| {
        f.space().await;
        let mut terms = input();
        terms.budget = Some(NewGoalBudget {
            amount: 100.0,
            unit: "EUR".into(),
            words: None,
        });
        terms.gates.push(NewGoalGate {
            wording: "Ask before spending".into(),
            person: f.person.person_id().into(),
        });
        terms.checks.push(target_check(None));
        terms.checks.push(NewGoalCheck {
            kind: Some(GoalCheckKind::Judgment),
            wording: Some("People can use it".into()),
            target: None,
            evidence_needed: None,
            decider: None,
        });
        let goal = set(f, &f.person, SPACE, terms).await.unwrap();
        assert_eq!(goal.key, "G-1");
        assert_eq!(goal.state, GoalState::Active);
        assert_eq!(goal.owner.id, uid(f.person.person_id()));
        let read = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
            .await
            .unwrap();
        assert_eq!(
            serde_json::to_value(&goal).unwrap(),
            serde_json::to_value(&read.goal).unwrap()
        );
        let value = serde_json::to_value(read).unwrap();
        assert_record(&value);
        let page = list_goals(&f.state, &f.agent, SPACE, GoalQuery::default(), page())
            .await
            .unwrap();
        assert_eq!(page.items[0].id, goal.id);
        assert!(!page.can_set);
        let events = wait_for_events(&f.database, 1, |event| event.kind == "goal.set")
            .await
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "goal.set")
                .count(),
            1
        );
    })
    .await;
}

fn assert_record(value: &Value) {
    assert!(value["short_link"].as_str().unwrap().contains("/g/"));
    assert_eq!(value["terms"]["version"], 1);
    assert_eq!(value["terms"]["cadence"], "weekly");
    assert_eq!(
        value["terms"]["outcome"]["parts"][0]["quoted"],
        "The team can use the release"
    );
    assert_eq!(value["checks_passed"], "Checks 0 of 3");
    assert_eq!(
        value["health"],
        json!({"health":null,"reason":"New · no agent yet","stated":null,"fired":[],"history":[]})
    );
    assert_new_checks(value);
    assert_eq!(value["terms"]["made"]["by"], value["owner"]);
    assert_eq!(value["terms"]["made"]["relayed"], Value::Null);
    assert_eq!(value["terms"]["made"]["edited"], Value::Null);
    for field in [
        "pursuer",
        "released",
        "next_update_due",
        "changes_waiting",
        "confirmation",
        "finished",
        "passed_on",
        "latest_update",
        "doing_now",
    ] {
        assert_eq!(value[field], Value::Null);
    }
    assert_eq!(
        value["spend"],
        json!({"words":"100 EUR budget · nothing reported", "budget": value["terms"]["budget"],"total":null,"other_units":[],"figures":[],"coverage":null,"stopped":[],"bounds":null})
    );
    assert_goal_optional_terms(value);
    assert_eq!(value["waiting"], json!([]));
    assert_eq!(
        value["work"],
        json!({"counts":{"planned":0,"working":0,"waiting":0,"done":0,"failed":0,"canceled":0},"questions":[],"results":[]})
    );
    assert_eq!(
        value["no_agent"]["line"],
        "No agent is working on this yet."
    );
    assert_eq!(value["no_agent"]["prompt"]["words"], "Work on G-1 in team:");
    assert_eq!(value["no_agent"]["needs_connect"], false);
}

fn assert_new_checks(value: &Value) {
    for (number, check) in value["checks"].as_array().unwrap().iter().enumerate() {
        assert_eq!(check["key"], format!("C-{}", number + 1));
        assert_eq!(check["state"], "not_checked");
        assert_eq!(check["wording_version"], 1);
        assert_eq!(check["evidence_needed"], Value::Null);
        assert_eq!(check["reset"], Value::Null);
        assert_eq!(check["findings"], json!([]));
    }
    let lines: Vec<_> = value["checks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["state_line"])
        .collect();
    let decides = format!(
        "{} decides · not decided yet",
        value["owner"]["name"].as_str().unwrap()
    );
    assert_eq!(
        lines,
        ["Not checked", "No reading yet · at most 120 ms", &decides]
    );
    assert_eq!(
        value["checks"][1]["target"],
        json!({"name":"Latency","unit":"ms","direction":"at_most","baseline":200.0,"target":120.0})
    );
    let mut decider = value["owner"].clone();
    decider["in_place"] = Value::Null;
    assert_eq!(value["checks"][2]["decider"], decider);
}

fn assert_goal_optional_terms(value: &Value) {
    let budget = &value["terms"]["budget"];
    assert_eq!(budget["amount"], 100.0);
    assert_eq!(budget["unit"], "EUR");
    assert_eq!(budget["words"]["parts"][0]["quoted"], "100 EUR");
    assert_eq!(value["terms"]["gates"].as_array().unwrap().len(), 1);
    assert!(value["terms"]["gates"][0]["id"].is_string());
    assert_eq!(value["terms"]["gates"][0]["person"], value["owner"]);
    assert_eq!(
        value["terms"]["gates"][0]["wording"]["parts"][0]["quoted"],
        "Ask before spending"
    );
}

#[tokio::test]
async fn set_goal_refuses_each_documented_error() {
    databases(async |f| {
        f.space().await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let (outsider, _) = org_member(
            &f.state,
            &TestCallerResolver::default(),
            &f.person,
            "outsider",
            &[],
        )
        .await;
        let mut bad = input();
        bad.due = "2000-01-01".into();
        let mut empty = input();
        empty.checks.clear();
        let mut target = input();
        target.checks[0] = target_check(Some("s"));
        for reference in [viewer.person_id(), outsider.person_id()] {
            let mut gate = input();
            gate.gates.push(NewGoalGate {
                wording: "Ask first".into(),
                person: reference.into(),
            });
            assert_goal_refusal(f, gate, ("validation.failed", None, Some("gates.person"))).await;
        }
        for (input, code, detail, field) in [
            (bad, "validation.failed", None, Some("due")),
            (empty, "validation.failed", None, Some("checks")),
            (
                target,
                "goal.unit_mismatch",
                Some("Not recorded: the baseline of C-1 is in s, not ms."),
                None,
            ),
            (
                judgment_goal(viewer.person_id()),
                "goal.decider_not_allowed",
                Some("Not saved: Viewers in Team can't decide a check."),
                None,
            ),
            (
                judgment_goal(outsider.person_id()),
                "goal.decider_not_allowed",
                Some("Not saved: only people in Team can decide a check."),
                None,
            ),
            (
                judgment_goal(&f.agent.agent.as_ref().unwrap().id),
                "goal.decider_not_allowed",
                Some("Not saved: only a person can decide a check."),
                None,
            ),
        ] {
            assert_goal_refusal(f, input, (code, detail, field)).await;
        }
    })
    .await;
}

async fn assert_goal_refusal(
    f: &Fixture,
    input: NewGoal,
    (code, detail, field): (&str, Option<&str>, Option<&str>),
) {
    let problem = set(f, &f.person, SPACE, input)
        .await
        .unwrap_err()
        .problem()
        .unwrap();
    assert_eq!(problem.code.code, code);
    if let Some(detail) = detail {
        assert_eq!(problem.detail, detail);
    }
    if let Some(field) = field {
        assert_eq!(problem.errors[0].field, field);
    }
    assert!(
        list_goals(&f.state, &f.person, SPACE, GoalQuery::default(), page())
            .await
            .unwrap()
            .items
            .is_empty()
    );
}

#[tokio::test]
async fn set_goal_refuses_callers_it_does_not_take() {
    databases(async |f| {
        f.space().await;
        let viewer = member(f, "viewer", SpaceRole::Viewer).await;
        let (outsider, _) = org_member(
            &f.state,
            &TestCallerResolver::default(),
            &f.person,
            "outside",
            &[],
        )
        .await;
        let outside_agent = Caller {
            agent: Some(lorebay_core::AgentIdentity {
                id: uuid::Uuid::now_v7().to_string(),
                name: "Outside".into(),
            }),
            ..outsider.clone()
        };
        f.state
            .run_write(async |write| new_space(write, &outsider, "elsewhere").await)
            .await
            .unwrap();
        f.join_agent(&outside_agent, "elsewhere").await;
        for (caller, code) in [
            (&viewer, "access.role_not_allowed"),
            (&f.agent, "caller.person_only"),
            (&outsider, "not_found.generic"),
            (&outside_agent, "not_found.generic"),
        ] {
            let problem = set(f, caller, SPACE, input())
                .await
                .unwrap_err()
                .problem()
                .unwrap();
            assert_eq!(problem.code.code, code);
            if code == "access.role_not_allowed" {
                assert_eq!(problem.detail, "Viewers in Team don't set goals.");
            }
        }
    })
    .await;
}

#[tokio::test]
async fn list_goals_narrows_orders_and_reads_versions() {
    databases(assert_lists).await;
}

async fn assert_lists(f: &Fixture) {
    f.space().await;
    let other = member(f, "other", SpaceRole::Contributor).await;
    let viewer = member(f, "viewer", SpaceRole::Viewer).await;
    let first = set(f, &f.person, SPACE, input()).await.unwrap();
    let mut earlier = input();
    earlier.due = "2099-01-01".into();
    let second = set(f, &other, SPACE, earlier).await.unwrap();
    let space = make_space(f, "other-space").await;
    set(f, &f.person, &space.id, input()).await.unwrap();
    let mine = GoalQuery {
        view: Some("mine".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, mine, page())
            .await
            .unwrap()
            .items
            .len(),
        1
    );
    let owner = GoalQuery {
        owner: Some("other".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, owner, page())
            .await
            .unwrap()
            .items[0]
            .id,
        second.id
    );
    let order = GoalQuery {
        order: Some("deadline".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, order, page())
            .await
            .unwrap()
            .items[0]
            .id,
        second.id
    );
    assert_namespace_pages(f, first.id).await;
    assert_versions_and_empty_space(f, &viewer).await;
}

#[tokio::test]
async fn goal_passes_on_when_its_owner_leaves_or_is_removed() {
    databases(async |f| {
        f.space().await;
        let lead = member(f, "new-owner", SpaceRole::Owner).await;
        for (number, cause) in ["member_left", "member_removed", "person_removed"]
            .into_iter()
            .enumerate()
        {
            let name = format!("owner{number}");
            let owner = member(f, &name, SpaceRole::Admin).await;
            let goal = set(f, &owner, SPACE, input()).await.unwrap();
            depart_owner(f, &owner, (&name, &lead), cause).await;
            let result = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
                .await
                .unwrap();
            let expected = if cause == "member_removed" {
                lead.person_id()
            } else {
                f.person.person_id()
            };
            assert_eq!(result.goal.owner.id, uid(expected));
            let passed = result.goal.passed_on.unwrap();
            assert_eq!(passed.cause, cause);
            assert_eq!(passed.from.id, uid(owner.person_id()));
            assert!(passed.words.starts_with("passed to "));
        }
        let events = wait_for_events(&f.database, 3, |event| event.kind == "goal.owner_changed")
            .await
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.kind == "goal.owner_changed")
                .count(),
            3
        );
    })
    .await;
}

#[tokio::test]
async fn goal_stays_with_a_contributor_and_passes_from_a_viewer() {
    databases(async |f| {
        f.space().await;
        for mode in ["contributor", "viewer", "cap", "archived_cap"] {
            let owner = member(f, mode, SpaceRole::Admin).await;
            let goal = set(f, &owner, SPACE, input()).await.unwrap();
            change_owner_role(f, &owner, mode).await;
            let result = get_goal(&f.state, &f.person, SPACE, &goal.key, None)
                .await
                .unwrap();
            let expected = if mode == "contributor" {
                owner.person_id()
            } else {
                f.person.person_id()
            };
            assert_eq!(result.goal.owner.id, uid(expected));
            assert_eq!(result.goal.passed_on.is_some(), mode != "contributor");
        }
        let events = wait_for_events(&f.database, 3, |event| event.kind == "goal.owner_changed")
            .await
            .unwrap();
        let operations: Vec<_> = events
            .iter()
            .filter(|event| event.kind == "goal.owner_changed")
            .map(|event| event.operation.as_str())
            .collect();
        assert_eq!(
            operations,
            ["ChangeMember", "ChangeSpaceRoleCap", "ChangeSpaceRoleCap"]
        );
    })
    .await;
}

#[tokio::test]
async fn set_goal_holds_its_owner_membership_until_commit() {
    with_postgres(async |f| {
        f.space().await;
        let holder = f.database.begin().await.unwrap();
        holder
            .query_one(
                Query::select()
                    .column(Alias::new("id"))
                    .from(Alias::new("member"))
                    .and_where(
                        Expr::col(Alias::new("space_id")).eq(uid(&lorebay_core::read_space(
                            &f.state, &f.person, SPACE,
                        )
                        .await
                        .unwrap()
                        .id)),
                    )
                    .and_where(Expr::col(Alias::new("account_id")).eq(uid(f.person.person_id())))
                    .and_where(Expr::col(Alias::new("agent_id")).is_null())
                    .lock(LockType::Update),
            )
            .await
            .unwrap();
        let (state, mut pid) = f.state_reporting_pid();
        let person = f.person.clone();
        let writing = tokio::spawn(async move {
            state
                .run_write(async |write| set_goal(write, &person, SPACE, input()).await)
                .await
        });
        let pid = super::helpers::next_pid(&mut pid).await;
        f.wait_for_lock(pid).await;
        wait_for_database_lock_waiters(&f.database, 1, |queries| {
            queries
                .iter()
                .any(|query| query.contains("\"member\"") && query.contains("FOR SHARE"))
        })
        .await
        .unwrap();
        holder.rollback().await.unwrap();
        assert_eq!(writing.await.unwrap().unwrap().key, "G-1");
    })
    .await;
}

#[tokio::test]
async fn read_inbox_record_omits_foreign_organization_goal_details() {
    databases(async |f| {
        f.space().await;
        let own = set(f, &f.person, SPACE, input()).await.unwrap();
        let other = other_tenant(f).await;
        let foreign = set(f, &other, SPACE, input()).await.unwrap();

        let own_fact = read_goal_inbox_fact(f, own.id, None).await.unwrap();
        assert_eq!(own_fact.title.as_deref(), Some("Launch plan"));
        assert_eq!(own_fact.state.as_deref(), Some("Active"));
        assert_eq!(own_fact.id.as_deref(), Some(own.id.to_string().as_str()));
        assert!(own_fact.short_link.is_some());

        let missing = read_goal_inbox_fact(f, uuid::Uuid::now_v7(), None).await;
        assert_eq!(missing, None);
        assert_eq!(read_goal_inbox_fact(f, foreign.id, None).await, None);
        assert_eq!(
            read_goal_inbox_fact(f, foreign.id, Some(&foreign.key)).await,
            Some(InboxRecordFact::builder().key(foreign.key).build())
        );
    })
    .await;
}

async fn read_goal_inbox_fact(
    f: &Fixture,
    id: uuid::Uuid,
    key: Option<&str>,
) -> Option<InboxRecordFact> {
    let scope = inbox_scope(&f.state, &f.person, "team", "inbox_read")
        .await
        .unwrap();
    let target = InboxRecordRef::builder()
        .id(id)
        .key(key.map(str::to_owned))
        .kind("goal")
        .build();
    f.state
        .run_server_read(async |handle| {
            Ok::<_, anyhow::Error>(
                read_inbox_record(handle.transaction(), f.state.settings(), &scope, &target)
                    .await?,
            )
        })
        .await
        .unwrap()
}

#[tokio::test]
async fn read_notifications_denies_foreign_organization_goals() {
    databases(async |f| {
        f.space().await;
        let own = set(f, &f.person, SPACE, input()).await.unwrap();
        let other = other_tenant(f).await;
        let foreign = set(f, &other, SPACE, input()).await.unwrap();

        let cand = |goal_id| {
            NotificationReadCandidate::builder()
                .id(uuid::Uuid::now_v7())
                .agent_id(None)
                .event_id(None)
                .kind(NotificationObjectKind::Notice)
                .refs(vec![("goal".into(), goal_id)])
                .space_id(Some(own.space.id))
                .type_key("goals.changed")
                .build()
        };
        let (own_cand, missing_cand, foreign_cand) =
            (cand(own.id), cand(uuid::Uuid::now_v7()), cand(foreign.id));
        let candidates = [own_cand.clone(), missing_cand.clone(), foreign_cand.clone()];
        let mut decisions = read_notifications_in(
            &f.database,
            Some(uid(&f.person.tenant_id)),
            Some(uid(&f.person.person_id)),
            &candidates,
        )
        .await
        .unwrap();

        match decisions.remove(&own_cand.id).unwrap() {
            NotificationReadDecision::Ready { names, .. } => {
                assert_eq!(names.get(&own.id).map(String::as_str), Some("Launch plan"));
            }
            NotificationReadDecision::Denied => {
                panic!("expected own goal notification to be ready")
            }
        }
        assert_eq!(
            decisions.remove(&missing_cand.id),
            Some(NotificationReadDecision::Denied)
        );
        assert_eq!(
            decisions.remove(&foreign_cand.id),
            Some(NotificationReadDecision::Denied)
        );
    })
    .await;
}

async fn make_space(f: &Fixture, slug: &str) -> lorebay_core::Space {
    f.state
        .run_write(async |write| new_space(write, &f.person, slug).await)
        .await
        .unwrap()
        .0
}

fn target_check(baseline_unit: Option<&str>) -> NewGoalCheck {
    NewGoalCheck {
        kind: Some(GoalCheckKind::Target),
        wording: None,
        evidence_needed: None,
        decider: None,
        target: Some(NewGoalTarget {
            name: "Latency".into(),
            unit: "ms".into(),
            direction: GoalDirection::AtMost,
            baseline: 200.0,
            baseline_unit: baseline_unit.map(str::to_owned),
            target: 120.0,
        }),
    }
}

async fn assert_namespace_pages(f: &Fixture, first: uuid::Uuid) {
    let mut cursor = None;
    let mut ids = Vec::new();
    loop {
        let result = list_namespace_goals(
            &f.state,
            &f.person,
            None,
            GoalQuery::default(),
            PageOptions {
                page_size: 1,
                cursor,
            },
        )
        .await
        .unwrap();
        ids.extend(result.items.iter().map(|goal| goal.id));
        cursor = result.next_cursor;
        if ids.len() == 1 {
            let space = make_space(f, "third-space").await;
            set(f, &f.person, &space.id, input()).await.unwrap();
        }
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(ids.len(), 3);
    let unique: HashSet<_> = ids.iter().collect();
    assert_eq!(unique.len(), 3);
    assert!(ids.contains(&first));
}

async fn assert_versions_and_empty_space(f: &Fixture, viewer: &Caller) {
    assert_eq!(
        get_goal(&f.state, &f.person, SPACE, "G-1", Some(1))
            .await
            .unwrap()
            .goal
            .terms
            .version,
        1
    );
    assert_eq!(
        get_goal(&f.state, &f.person, SPACE, "G-1", Some(2))
            .await
            .unwrap_err()
            .problem()
            .unwrap()
            .code
            .code,
        "not_found.generic"
    );
    let bad = GoalQuery {
        view: Some("unknown".into()),
        ..GoalQuery::default()
    };
    assert_eq!(
        list_goals(&f.state, &f.person, SPACE, bad, page())
            .await
            .unwrap_err()
            .problem()
            .unwrap()
            .code
            .code,
        "validation.failed"
    );
    let empty = make_space(f, "empty").await;
    add_space_member(&f.state, &f.person, &empty.id, "viewer", SpaceRole::Viewer)
        .await
        .unwrap();
    let result = list_goals(&f.state, viewer, &empty.id, GoalQuery::default(), page())
        .await
        .unwrap();
    assert_eq!(result.empty.as_deref(), Some("No goals yet"));
    assert!(!result.can_set);
}

async fn depart_owner(f: &Fixture, owner: &Caller, (name, lead): (&str, &Caller), cause: &str) {
    if cause == "person_removed" {
        f.state
            .run_write(async |write| {
                remove_person(write, &owner.tenant_id, owner.person_id()).await
            })
            .await
            .unwrap();
    } else {
        let actor = if cause == "member_left" { owner } else { lead };
        remove_space_member(&f.state, actor, SPACE, name, RemovalConfirmation::Confirmed)
            .await
            .unwrap();
    }
}

async fn change_owner_role(f: &Fixture, owner: &Caller, mode: &str) {
    if mode == "archived_cap" {
        archive_space(&f.state, &f.person, SPACE, true)
            .await
            .unwrap();
    }
    if mode.ends_with("cap") {
        f.state
            .run_write(async |write| {
                change_space_role_cap(
                    write,
                    &owner.tenant_id,
                    TenantKind::Org,
                    owner.person_id(),
                    SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "Team policy").unwrap(),
                    true,
                )
                .await
            })
            .await
            .unwrap();
    } else {
        change_space_member_role(
            &f.state,
            &f.person,
            SPACE,
            mode,
            if mode == "viewer" {
                SpaceRole::Viewer
            } else {
                SpaceRole::Contributor
            },
        )
        .await
        .unwrap();
    }
    if mode == "archived_cap" {
        restore_space(&f.state, &f.person, SPACE).await.unwrap();
    }
}
