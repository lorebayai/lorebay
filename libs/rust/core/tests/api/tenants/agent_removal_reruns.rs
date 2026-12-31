use crate::helpers::{Gates, RefuseRead};
use lorebay_core::{readable_agent_departure, remove_agent};
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::{Context, Result};
use lorebay_core::{
    AgentMembershipError, Caller, OrgRole, RemovalConfirmation, RemoveAgentInput, Space,
    SpaceChanges, archive_space, change_space, leave_space, read_space, remove_agent_for_sponsor,
    remove_agent_for_sponsor_keyed,
};
use lorebay_http::{
    DEFAULT_WRITE_REPLAY, IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall,
};
use uuid::Uuid;

use super::{Fixture, SPACE, org_member, with_postgres, with_sqlite};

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
async fn agent_departure_hides_denied_work_key_but_counts_its_task() {
    with_postgres(async |fixture| assert_denied_departure_work(fixture).await.unwrap()).await;
    with_sqlite(async |fixture, _| assert_denied_departure_work(fixture).await.unwrap()).await;
}

async fn assert_denied_departure_work(fixture: &Fixture) -> Result<()> {
    fixture.space().await;
    let task = fixture.task("Working for the sponsor").await;
    let owner = &fixture.person;
    let preview = remove_agent(&fixture.state, owner, SPACE, fixture.agent.agent()?, false).await?;
    assert_eq!(preview.effects.canceled_task_keys[0].key, task.key);
    assert_eq!(
        serde_json::to_value(&preview.effects.canceled_task_keys[0])?["title"],
        "Working for the sponsor"
    );
    let denied = fixture.state_with(Gates {
        caller_policy: Some(Arc::new(RefuseRead {
            operation: "get_task",
            space_id: None,
        })),
        ..Gates::default()
    });

    let visible = readable_agent_departure(&denied, owner, preview.effects).await?;

    assert_eq!(visible.working_tasks, 1);
    assert!(visible.canceled_task_keys.is_empty());
    Ok(())
}
