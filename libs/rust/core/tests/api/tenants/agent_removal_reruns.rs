use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use anyhow::{Context, Result};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use lorebay_core::{
    AgentIdentity, AgentMembershipError, AgentRemoval, AllowAll, Allowance, CallContext,
    CallOperation, CallTarget, Caller, CallerPolicy, LibraryState, NewSpace, OrgRole,
    PersonDetails, RemovalConfirmation, RemoveAgentInput, Space, SpaceChanges, SpaceMemberFilters,
    TenantKind, WriteOperation, add_person, archive_space, change_space, create_space_as_owner,
    leave_space, list_space_members, read_space, remove_agent_for_sponsor,
    remove_agent_for_sponsor_keyed,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall,
};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use uuid::Uuid;

use super::{Fixture, Gates, Records, SPACE, org_member, page, with_postgres, with_sqlite};

#[tokio::test]
async fn sponsored_removal_omits_archived_space_name_after_admin_leaves() {
    with_postgres(async |fixture| assert_archived_refusal(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_archived_refusal(fixture).await.unwrap()).await;
}

async fn assert_archived_refusal(fixture: &Fixture) -> Result<()> {
    let (state, owner) = (&fixture.state, &fixture.person);
    let (former, space) = renamed_space_after_admin_left(fixture).await?;
    archive_space(state, owner, &space.id, true).await?;

    let input = RemoveAgentInput::builder()
        .agent(fixture.agent.agent()?)
        .sponsor(Some("alice".into()))
        .confirm(false)
        .build();
    let current = Caller {
        org_role: Some(OrgRole::Admin),
        ..owner.clone()
    };
    for (caller, name) in [(&former, "The space"), (&current, space.name.as_str())] {
        let refusal = remove_agent_for_sponsor(state, caller, &space.id, input.clone())
            .await
            .err()
            .context("expected an archive refusal")?;
        assert!(
            matches!(&refusal, AgentMembershipError::Space(error) if error.code() == "space.archived")
        );
        assert_eq!(
            refusal.to_string(),
            format!("{name} is archived. Ask an Owner to restore it in the space's Settings.")
        );
    }
    Ok(())
}

#[tokio::test]
async fn sponsored_removal_receipts_omit_names_after_admin_leaves() {
    with_postgres(async |fixture| assert_removal_receipts(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_removal_receipts(fixture).await.unwrap()).await;
}

async fn assert_removal_receipts(fixture: &Fixture) -> Result<()> {
    let (former, space) = renamed_space_after_admin_left(fixture).await?;
    let state = &fixture.state;
    let agent = fixture.agent.agent()?;
    let mut input = RemoveAgentInput::builder()
        .agent(agent)
        .sponsor(Some("alice".into()))
        .confirm(false)
        .build();
    let current = Caller {
        org_role: Some(OrgRole::Admin),
        ..fixture.person.clone()
    };
    let preview = remove_agent_for_sponsor(state, &current, &space.id, input.clone()).await?;
    assert_eq!(
        (preview.space.name, preview.space.slug),
        (space.name, space.slug)
    );
    let preview = remove_agent_for_sponsor(state, &former, &space.id, input.clone()).await?;
    assert_eq!(preview.outcome, "preview");
    assert_eq!(preview.space.id, space.id);
    assert!(preview.space.name.is_empty() && preview.space.slug.is_empty());

    input.confirm = true;
    let call = RouteCall::builder()
        .method("DELETE")
        .route("/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}")
        .tenant_id(Uuid::parse_str(&former.tenant_id)?)
        .object_ids(vec![Uuid::parse_str(&space.id)?, Uuid::parse_str(agent)?])
        .build();
    let keyed = KeyedWrite {
        caller: IdempotencyCaller::Account(Uuid::parse_str(former.person_id())?),
        key: IdempotencyKey::parse(&Uuid::now_v7().to_string(), DEFAULT_WRITE_REPLAY)
            .context("expected a valid removal replay key")?,
        digest: RequestDigest::of(
            &call,
            &serde_json::json!({"confirm":true,"sponsor":"alice"}),
        )?,
        call,
        received_at: SystemTime::now(),
    };
    for _ in 0..2 {
        let done =
            remove_agent_for_sponsor_keyed(state, &former, &space.id, input.clone(), Some(&keyed))
                .await?;
        assert_eq!(done.outcome, "done");
        assert_eq!(done.space.id, space.id);
        assert!(done.space.name.is_empty() && done.space.slug.is_empty());
    }
    Ok(())
}

async fn renamed_space_after_admin_left(fixture: &Fixture) -> Result<(Caller, Space)> {
    fixture.space().await;
    let (state, owner) = (&fixture.state, &fixture.person);
    let (mut former, _) = org_member(state, &Default::default(), owner, "dana", &[SPACE]).await;
    former.org_role = Some(OrgRole::Admin);
    let space = read_space(state, owner, SPACE).await?;
    leave_space(
        state,
        &former,
        &space.id,
        &Default::default(),
        RemovalConfirmation::Confirmed,
    )
    .await?;
    let changes = SpaceChanges::new(
        Some("Renamed after departure".into()),
        None,
        Some("renamed-team".into()),
        None,
        None,
    )?;
    let renamed = state
        .run_write(async |write| change_space(write, owner, &space.id, changes).await)
        .await?;
    Ok((former, renamed))
}

#[tokio::test]
async fn remove_agent_runs_again_when_its_space_changes_before_lock() {
    with_postgres(async |fixture| finishes_in_asked_space(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| finishes_in_asked_space(fixture).await.unwrap()).await;
}

#[tokio::test]
async fn remove_agent_answers_timeout_when_its_space_keeps_changing() {
    with_postgres(async |fixture| times_out(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| times_out(fixture).await.unwrap()).await;
}

async fn finishes_in_asked_space(fixture: &Fixture) -> Result<()> {
    let spaces = three_spaces(fixture).await?;
    let rows = [
        (None, &spaces.b),
        (None, &spaces.c),
        (Some("alice"), &spaces.b),
        (Some("alice"), &spaces.c),
    ];
    for (row, (sponsor, other)) in rows.into_iter().enumerate() {
        let agent = joined_agent(fixture, &spaces, &format!("racer {row}")).await?;
        let race = Race::new(fixture, 1, Movement::in_attempt(fixture, other)?);
        let removal = race
            .remove(fixture, &spaces.slug, (&agent, sponsor))
            .await?;
        assert_eq!(
            (removal.outcome.as_str(), &removal.space.id),
            ("done", &spaces.a),
            "row {row}"
        );
        assert!(!joined(fixture, &spaces.a, &agent).await?, "row {row}");
        assert!(joined(fixture, &spaces.b, &agent).await?, "row {row}");
        assert_eq!(race.removal_spaces(), [Some(Uuid::parse_str(&spaces.a)?)]);
        let asked = (spaces.slug.clone(), Some(spaces.a.clone()));
        assert_eq!(race.asked(), vec![asked; 2], "row {row}");
    }
    Ok(())
}

async fn times_out(fixture: &Fixture) -> Result<()> {
    let spaces = three_spaces(fixture).await?;
    for (row, sponsor) in [None, Some("alice")].into_iter().enumerate() {
        let agent = joined_agent(fixture, &spaces, &format!("racer {row}")).await?;
        let movement = Movement::in_attempt(fixture, &spaces.b)?;
        let race = Race::new(fixture, usize::MAX, movement);
        let error = race
            .remove(fixture, &spaces.slug, (&agent, sponsor))
            .await
            .err()
            .context("expected the removal to stop")?;
        let problem = error.problem().context("expected a problem")?;
        assert_eq!(
            (problem.code.code, problem.code.status, problem.retry_after),
            ("server.timeout", 503, None),
            "row {row}"
        );
        let asked = (spaces.slug.clone(), Some(spaces.a.clone()));
        assert_eq!(race.asked(), vec![asked; 4], "row {row}");
        assert!(joined(fixture, &spaces.a, &agent).await?, "row {row}");
        assert!(joined(fixture, &spaces.b, &agent).await?, "row {row}");
        assert!(race.removal_spaces().is_empty(), "row {row}");
    }
    Ok(())
}

struct Spaces {
    a: String,
    b: String,
    c: String,
    /// The retained slug of `a`.
    slug: String,
}

/// Alice owns `a` and `b`, and isn't in `c`.
async fn three_spaces(fixture: &Fixture) -> Result<Spaces> {
    let alice = &fixture.person;
    let bob = Caller {
        person_id: Uuid::now_v7().to_string(),
        ..alice.clone()
    };
    fixture
        .state
        .run_write(async |write| {
            add_person(
                write,
                &bob.tenant_id,
                TenantKind::Org,
                &bob.person_id,
                PersonDetails::new("bob".into(), "Bob".into())?,
            )
            .await
        })
        .await?;
    let a = owned_space(fixture, alice, "reruns-a").await?;
    let b = owned_space(fixture, alice, "reruns-b").await?;
    let c = owned_space(fixture, &bob, "reruns-c").await?;
    change_slug(&fixture.state, alice, &a, "reruns-a-current").await?;
    Ok(Spaces {
        a,
        b,
        c,
        slug: "reruns-a".into(),
    })
}

async fn owned_space(fixture: &Fixture, owner: &Caller, slug: &str) -> Result<String> {
    let input = NewSpace::new(slug.into(), Some(slug.into()))?;
    Ok(create_space_as_owner(&fixture.state, owner, input)
        .await?
        .id)
}

async fn change_slug(state: &LibraryState, by: &Caller, space: &str, slug: &str) -> Result<()> {
    state
        .run_write(async |write| {
            let changes = SpaceChanges::new(None, None, Some(slug.into()), None, None)?;
            change_space(write, by, space, changes).await
        })
        .await?;
    Ok(())
}

/// A new agent for each removal, since removing one that has left writes no record.
async fn joined_agent(fixture: &Fixture, spaces: &Spaces, name: &str) -> Result<String> {
    let agent = Caller {
        agent: Some(AgentIdentity {
            id: Uuid::now_v7().to_string(),
            name: name.into(),
        }),
        ..fixture.person.clone()
    };
    fixture.join_agent(&agent, &spaces.a).await;
    fixture.join_agent(&agent, &spaces.b).await;
    Ok(agent.agent()?.to_owned())
}

async fn joined(fixture: &Fixture, space: &str, agent: &str) -> Result<bool> {
    let members = list_space_members(
        &fixture.state,
        &fixture.person,
        space,
        page(),
        SpaceMemberFilters::default(),
    )
    .await?;
    Ok(members
        .items
        .iter()
        .flat_map(|member| &member.agents)
        .any(|member| member.agent.id == agent))
}

struct Race {
    state: LibraryState,
    policy: Arc<MovesSlug>,
    records: Records,
}

impl Race {
    fn new(fixture: &Fixture, moves: usize, movement: Movement) -> Self {
        let policy = Arc::new(MovesSlug {
            moves,
            movement,
            asked: Mutex::default(),
        });
        let records = Records::default();
        let state = fixture.state_with(Gates {
            caller_policy: Some(policy.clone()),
            records: Some(records.clone()),
            ..Gates::default()
        });
        Self {
            state,
            policy,
            records,
        }
    }

    async fn remove(
        &self,
        fixture: &Fixture,
        slug: &str,
        (agent, sponsor): (&str, Option<&str>),
    ) -> Result<AgentRemoval, AgentMembershipError> {
        let mut caller = fixture.person.clone();
        if sponsor.is_some() {
            // The default policy gives `manage_agents` to Admins only.
            caller.org_role = Some(OrgRole::Admin);
        }
        let input = RemoveAgentInput::builder()
            .agent(agent)
            .sponsor(sponsor.map(str::to_owned))
            .confirm(true)
            .build();
        remove_agent_for_sponsor(&self.state, &caller, slug, input).await
    }

    fn asked(&self) -> Vec<(String, Option<String>)> {
        self.policy
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn removal_spaces(&self) -> Vec<Option<Uuid>> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .flatten()
            .filter(|record| record.operation == WriteOperation::RemoveAgent)
            .map(|record| record.refs[0].space_id)
            .collect()
    }
}

/// How the call's slug comes to name another space.
enum Movement {
    /// In the removal's own transaction, so a rolled-back attempt also undoes the move.
    InAttempt { tenant: Uuid, to: Uuid },
}

impl Movement {
    fn in_attempt(fixture: &Fixture, to: &str) -> Result<Self> {
        Ok(Self::InAttempt {
            tenant: Uuid::parse_str(&fixture.person.tenant_id)?,
            to: Uuid::parse_str(to)?,
        })
    }

    async fn apply(&self, transaction: &DatabaseTransaction, slug: &str) -> Result<()> {
        match self {
            // SQLite admits no second writer; a product policy never writes.
            Self::InAttempt { tenant, to } => {
                let moved = transaction
                    .execute(
                        Query::update()
                            .table(Alias::new("space_slug"))
                            .value(Alias::new("space_id"), *to)
                            .and_where(Expr::col(Alias::new("tenant_id")).eq(*tenant))
                            .and_where(Expr::col(Alias::new("slug")).eq(slug)),
                    )
                    .await?;
                anyhow::ensure!(moved.rows_affected() == 1, "{slug} didn't move");
                Ok(())
            }
        }
    }
}

/// Moves the slug as each of the first `moves` removal questions is allowed, before the lookup.
struct MovesSlug {
    moves: usize,
    movement: Movement,
    asked: Mutex<Vec<(String, Option<String>)>>,
}

impl CallerPolicy for MovesSlug {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        async move {
            if call.operation != CallOperation::Write(WriteOperation::RemoveAgent) {
                return Ok(Allowance::Allowed);
            }
            let CallTarget::Space(slug) = call.target else {
                anyhow::bail!("RemoveAgent names a space");
            };
            let question = {
                let mut asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
                asked.push((slug.to_owned(), call.space.map(|space| space.id.clone())));
                asked.len()
            };
            if question <= self.moves {
                self.movement.apply(transaction, slug).await?;
            }
            Ok(Allowance::Allowed)
        }
        .boxed()
    }
}
