use std::collections::HashSet;
use std::pin::pin;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use lorebay_auth::{
    AccountStore, AuthState, NewSetupLink, SetupLinkAcceptance, SetupLinkAccepted, SetupLinkError,
    SetupLinkGiven, VerifiedCaller, accept_setup_link_in_transaction, accepted_spaces_in,
    create_setup_link, live_setup_link_ids_in, read_setup_link_in, setup_link_offers_in,
};
use lorebay_core::{
    ActorChannel, Caller, LeaveRecipients, NewSpace, OrgRole, RemovalConfirmation, SetupLinkSpace,
    SetupLinkSpaceOffer, SpaceChanges, SpaceRole, SpaceVisibility, add_space_member, archive_space,
    change_space, create_space_as_owner, delete_space, join_space_in, leave_space,
    read_roles_in_spaces,
};
use lorebay_database::begin_read;
use sea_orm::sea_query::{Alias, Expr, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use uuid::Uuid;

use super::account_deletion::org_person_identity;
use super::helpers::{
    AuthHarness, TestDatabase, auth_request, auth_request_with_headers, change_space_member_role,
    create_browser_session, create_password_account, response_json, token,
    wait_for_database_lock_waiters, with_database,
};
use super::org_people::make_org;

#[tokio::test]
async fn setup_link_adds_its_spaces() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let retired = team.space("retired", &[]).await?;
        let launch = team.space("launch", &[]).await?;
        let alice = team.person("alice").await?;
        let offers = [
            offer(design, SpaceRole::Viewer, Some(alice)),
            offer(retired, SpaceRole::Contributor, None),
            viewer_ceiling(launch),
        ];
        let link = team.give(&offers).await?;
        archive_space(&team.state.library, &team.alice, "retired", true).await?;
        let accepted = team.accept("dana", &link).await?;
        assert!(accepted.space_unavailable);
        assert_eq!(
            held(&accepted.spaces),
            [("design", SpaceRole::Viewer), ("launch", SpaceRole::Viewer)]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_joins_only_eligible_further_spaces() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let launch = team.space("launch", &[]).await?;
        let retired = team.space("retired", &[]).await?;
        let deleted = team.space("discarded", &[]).await?;
        let (private, foreign) = private_and_foreign_spaces(&team).await?;
        let (library, alice) = (&team.state.library, &team.alice);
        archive_space(library, alice, "retired", true).await?;
        archive_space(library, alice, "discarded", true).await?;
        delete_space(library, alice, "discarded", true, Some("discarded")).await?;
        let link = team
            .give(&[offer(
                design,
                SpaceRole::Viewer,
                Some(team.person("alice").await?),
            )])
            .await?;
        let mut request = team.request("dana", &link).await?;
        request.spaces = vec![foreign, launch, private, retired, design, deleted, launch];
        let accepted = team.accept_request(request).await?;
        assert_eq!(
            held(&accepted.spaces),
            [
                ("design", SpaceRole::Viewer),
                ("launch", SpaceRole::Contributor)
            ]
        );
        assert!(!accepted.space_unavailable);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_skips_further_spaces_when_sole_offer_archived() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let launch = team.space("launch", &[]).await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        archive_space(&team.state.library, &team.alice, "design", true).await?;
        let mut request = team.request("dana", &link).await?;
        request.spaces = vec![launch];
        let accepted = team.accept_request(request).await?;
        assert!(accepted.spaces.is_empty());
        assert!(accepted.space_unavailable);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_caps_further_spaces_at_acceptance_role_ceiling() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let launch = team.space("launch", &[]).await?;
        let retired = team.space("retired", &[]).await?;
        let design = team.space("design", &[]).await?;
        let link = team
            .give(&[
                offer(retired, SpaceRole::Contributor, None),
                offer(design, SpaceRole::Contributor, None),
                offer(
                    launch,
                    SpaceRole::Contributor,
                    Some(team.person("bob").await?),
                ),
            ])
            .await?;
        archive_space(&team.state.library, &team.alice, "retired", true).await?;
        let mut request = team.request("dana", &link).await?;
        request.spaces = vec![launch];
        request.space_role_ceiling = Some(SpaceRole::Viewer);
        let accepted = team.accept_request(request).await?;
        assert_eq!(
            held(&accepted.spaces),
            [("design", SpaceRole::Viewer), ("launch", SpaceRole::Viewer)]
        );
        assert!(accepted.space_unavailable);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_skips_further_spaces_for_existing_org_member() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let launch = team.space("launch", &[]).await?;
        let design = team.space("design", &[]).await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        let mut request = team.request("bob", &link).await?;
        request.spaces = vec![launch];
        let accepted = team.accept_request(request).await?;
        assert_eq!(held(&accepted.spaces), [("design", SpaceRole::Contributor)]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_is_consumed_once_with_further_spaces() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let launch = team.space("launch", &[]).await?;
        let link = team.give(&[]).await?;
        let mut request = team.request("dana", &link).await?;
        request.spaces = vec![launch];
        let (accepted, repeated) = if let Some(observer) = &db.observer {
            let first_tx = team.race_transaction().await?;
            let second_tx = team.race_transaction().await?;
            let (entered, resume) = team.harness.hold.pause_next_commit();
            let mut first = pin!(team.accept_on(first_tx, request.clone()));
            tokio::select! {
                entered = entered => entered?,
                result = &mut first => {
                    result?;
                    anyhow::bail!("acceptance finished before the commit gate");
                }
            }
            let second = team.accept_on(second_tx, request);
            let release = async {
                let waiting = wait_for_database_lock_waiters(observer, 1, |queries| {
                    queries[0].contains("FOR NO KEY UPDATE") && queries[0].contains("\"account\"")
                })
                .await;
                let _ = resume.send(());
                waiting
            };
            let (first, second, waiting) = tokio::join!(first, second, release);
            waiting?;
            (first?, second)
        } else {
            (
                team.accept_request(request.clone()).await?,
                team.accept_request(request).await,
            )
        };
        assert!(matches!(repeated, Err(SetupLinkError::Ended)));
        assert_eq!(held(&accepted.spaces), [("launch", SpaceRole::Contributor)]);
        let dana = team.person("dana").await?;
        let tx = begin_read(team.state.database.connection()).await?;
        let roles = read_roles_in_spaces(&tx, team.tenant, dana, &[launch]).await?;
        assert_eq!(roles.get(&launch), Some(&SpaceRole::Contributor));
        tx.commit().await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_live_ids_hide_links_from_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let used = team.give(&[]).await?;
        team.accept("dana", &used).await?;
        let link = team.give(&[]).await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let tenant = Uuid::parse_str(&rival.tenant.id)?;

        let tx = begin_read(team.state.database.connection()).await?;
        let own =
            live_setup_link_ids_in(&tx, &team.state, team.tenant, &[used.id, link.id]).await?;
        assert_eq!(own, HashSet::from([link.id]));
        let ids = live_setup_link_ids_in(&tx, &team.state, tenant, &[link.id]).await?;
        assert!(ids.is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_stored_offers_return_not_found_in_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let other = team.space("other", &[]).await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let tenant = Uuid::parse_str(&rival.tenant.id)?;
        let foreign_giver = Uuid::parse_str(&rival.person.id)?;
        let alice = Uuid::parse_str(&team.alice.person_id)?;
        let valid = offer(design, SpaceRole::Viewer, Some(alice));
        let invalid = offer(other, SpaceRole::Viewer, Some(foreign_giver));
        let link = team.give(&[valid, invalid]).await?;

        let tx = begin_read(team.state.database.connection()).await?;
        let offers = setup_link_offers_in(&tx, team.tenant, link.id).await?;
        assert_eq!(offers, [valid]);
        assert!(matches!(
            setup_link_offers_in(&tx, tenant, link.id).await,
            Err(SetupLinkError::NotFound)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_recipient_may_choose_only_local_open_spaces() -> Result<()> {
    with_database(async |db| {
        let mut team = Team::new(db).await?;
        let launch = team.space("launch", &[]).await?;
        let (vault, foreign) = private_and_foreign_spaces(&team).await?;
        let link = team.give(&[]).await?;
        let code = link.code.as_ref().context("code")?.expose();
        let path = format!("/me/setup-links/by-code?code={code}");
        let read =
            response_json(auth_request(&team.harness.state, Method::GET, &path, Value::Null, None).await?, StatusCode::OK).await?;
        let open_ids: Vec<&str> = read["open_spaces"]
            .as_array()
            .context("open_spaces")?
            .iter()
            .filter_map(|s| s["id"].as_str())
            .collect();
        assert!(open_ids.contains(&launch.to_string().as_str()));

        let newcomer = newcomer_session(&mut team).await?;
        let bearer = token(&newcomer)?;
        for bad in [vault, foreign] {
            let body = json!({"setup_link": link.id, "revision": link.revision, "code": code, "spaces": [bad]});
            let refusal = accept_via_http(&team.harness.state, bearer, body, StatusCode::NOT_FOUND).await?;
            assert_eq!(refusal["code"], "not_found.generic");
        }
        let body = json!({"setup_link": link.id, "revision": link.revision, "code": code, "spaces": [launch]});
        let joined = accept_via_http(&team.harness.state, bearer, body, StatusCode::CREATED).await?;
        let granted = joined["spaces"]
            .as_array()
            .context("spaces")?
            .iter()
            .any(|s| s["id"] == launch.to_string());
        assert!(granted, "{joined}");
        Ok(())
    })
    .await
}

async fn private_and_foreign_spaces(team: &Team) -> Result<(Uuid, Uuid)> {
    team.space("vault", &[]).await?;
    let changes = SpaceChanges::with_access(
        None,
        None,
        None,
        (None, None),
        (Some(SpaceVisibility::Private), None, None),
    )?;
    let vault = team
        .state
        .library
        .run_write(async |write| change_space(write, &team.alice, "vault", changes).await)
        .await?
        .id
        .parse::<Uuid>()?;
    let _rival = make_org(&team.harness, "bob", "rival").await?;
    let rival_owner = caller_in(&team.state, "bob", "rival").await?;
    let foreign = create_space_as_owner(
        &team.state.library,
        &rival_owner,
        NewSpace::new("Foreign".into(), None)?,
    )
    .await?
    .id
    .parse::<Uuid>()?;
    Ok((vault, foreign))
}

async fn accept_via_http(
    state: &AuthState,
    bearer: &str,
    body: Value,
    status: StatusCode,
) -> Result<Value> {
    let key = Uuid::now_v7().to_string();
    let response = auth_request_with_headers(
        state,
        (Method::POST, "/namespaces/studio/people"),
        body,
        Some(bearer),
        &[("Idempotency-Key", key.as_str())],
    )
    .await?;
    response_json(response, status).await
}

async fn newcomer_session(team: &mut Team) -> Result<Value> {
    let accounts = team
        .harness
        .store
        .clone()
        .database_accounts()
        .context("database accounts")?;
    team.harness.bind_database_accounts(&accounts).await?;
    create_password_account(accounts.as_ref(), "erin", "test-password").await?;
    create_browser_session(&team.harness.state, "erin").await
}

#[tokio::test]
async fn setup_link_gives_no_space_when_offerer_can_no_longer_add_the_role() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let link = team.offer_from_bob().await?;
        let library = &team.state.library;
        change_space_member_role(library, &team.alice, "design", "bob", SpaceRole::Viewer).await?;
        team.assert_gives_no_space("dana", &link).await
    })
    .await
}

#[tokio::test]
async fn create_setup_link_refuses_space_of_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let mut link = team.link(Some(vec![offer(design, SpaceRole::Contributor, None)]));
        link.tenant_id = Uuid::parse_str(&rival.tenant.id)?;
        assert!(matches!(
            create_setup_link(&team.harness.state, link).await,
            Err(SetupLinkError::InvalidSpaces)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn accepted_spaces_returns_not_found_for_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let rival = Uuid::parse_str(&rival.tenant.id)?;
        // Signing in writes, so it can't wait inside the read on SQLite.
        let alice = team.person("alice").await?;
        let read = begin_read(team.state.database.connection()).await?;
        assert!(matches!(
            accepted_spaces_in(&read, rival, link.id, alice).await,
            Err(SetupLinkError::NotFound)
        ));
        read.commit().await?;
        Ok(())
    })
    .await
}

/// alice owns the organization, bob and carol belong to it and dana doesn't.
struct Team {
    harness: AuthHarness,
    state: AuthState,
    tenant: Uuid,
    alice: Caller,
}

impl Team {
    async fn new(db: &TestDatabase) -> Result<Self> {
        let harness = AuthHarness::with_people(db, &["alice", "bob", "carol", "dana"]).await?;
        let org = make_org(&harness, "alice", "studio").await?;
        let tenant = Uuid::parse_str(&org.tenant.id)?;
        let (state, _) = harness
            .apply_org(tenant, "studio", &["alice", "bob", "carol"])
            .await?;
        let alice = caller(&state, "alice").await?;
        Ok(Self {
            harness,
            state,
            tenant,
            alice,
        })
    }

    async fn person(&self, username: &str) -> Result<Uuid> {
        Ok(Uuid::parse_str(
            &caller(&self.state, username).await?.person_id,
        )?)
    }

    async fn account(&self, username: &str) -> Result<Uuid> {
        let personal = self.harness.personal_tenant(username).await?;
        self.harness.account_id_from_records(&personal.id)
    }

    /// A space alice owns, named by its slug, with `members` in it.
    async fn space(&self, slug: &str, members: &[(&str, SpaceRole)]) -> Result<Uuid> {
        let library = &self.state.library;
        let input = NewSpace::new(slug.to_owned(), None)?;
        let space = create_space_as_owner(library, &self.alice, input).await?;
        for (username, role) in members {
            add_space_member(library, &self.alice, slug, username, *role).await?;
        }
        Ok(Uuid::parse_str(&space.id)?)
    }

    fn link(&self, spaces: Option<Vec<SetupLinkSpaceOffer>>) -> NewSetupLink {
        NewSetupLink::builder()
            .tenant_id(self.tenant)
            .role(OrgRole::Member)
            .spaces(spaces)
            .build()
    }

    async fn give(&self, spaces: &[SetupLinkSpaceOffer]) -> Result<SetupLinkGiven> {
        let link = self.link(Some(spaces.to_vec()));
        Ok(create_setup_link(&self.harness.state, link).await?)
    }

    /// bob, an Admin of "design", offers it to the person he invites.
    async fn offer_from_bob(&self) -> Result<SetupLinkGiven> {
        let design = self.space("design", &[("bob", SpaceRole::Admin)]).await?;
        let bob = self.person("bob").await?;
        self.give(&[offer(design, SpaceRole::Contributor, Some(bob))])
            .await
    }

    async fn accept(
        &self,
        username: &str,
        link: &SetupLinkGiven,
    ) -> Result<SetupLinkAccepted, SetupLinkError> {
        self.accept_request(self.request(username, link).await?)
            .await
    }

    async fn request(
        &self,
        username: &str,
        link: &SetupLinkGiven,
    ) -> Result<SetupLinkAcceptance, SetupLinkError> {
        Ok(SetupLinkAcceptance::builder()
            .account_id(self.account(username).await?)
            .tenant_id(self.tenant)
            .link(link.id)
            .revision(link.revision)
            .code(link.code.clone())
            .channel(ActorChannel::Web)
            .build())
    }

    async fn accept_request(
        &self,
        request: SetupLinkAcceptance,
    ) -> Result<SetupLinkAccepted, SetupLinkError> {
        let tx = self
            .harness
            .state
            .database
            .begin_write()
            .await
            .map_err(anyhow::Error::from)?;
        self.accept_on(tx, request).await
    }

    async fn race_transaction(&self) -> Result<DatabaseTransaction> {
        let tx = self.harness.state.database.begin_write().await?;
        // The commit gate must remain open while observing the second caller's lock wait.
        let timeout = Func::cust(Alias::new("set_config")).args([
            "transaction_timeout".into(),
            "0".into(),
            true.into(),
        ]);
        tx.execute(&Query::select().expr(Expr::from(timeout)).to_owned())
            .await?;
        Ok(tx)
    }

    async fn accept_on(
        &self,
        tx: DatabaseTransaction,
        request: SetupLinkAcceptance,
    ) -> Result<SetupLinkAccepted, SetupLinkError> {
        let state = &self.harness.state;
        let outcome = accept_setup_link_in_transaction(state, &tx, request).await?;
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        Ok(outcome.value)
    }

    /// Neither the link's view nor its acceptance names a space for this account.
    async fn assert_gives_no_space(&self, username: &str, link: &SetupLinkGiven) -> Result<()> {
        let account = Some(self.account(username).await?);
        let read = begin_read(self.state.database.connection()).await?;
        let view = read_setup_link_in(&read, &self.harness.state, self.tenant, link.id, account);
        assert!(view.await?.spaces.is_empty());
        read.commit().await?;
        assert!(self.accept(username, link).await?.spaces.is_empty());
        Ok(())
    }
}

async fn caller(state: &AuthState, username: &str) -> Result<Caller> {
    caller_in(state, username, "studio").await
}

async fn caller_in(state: &AuthState, username: &str, org: &str) -> Result<Caller> {
    let session = create_browser_session(state, username).await?;
    let identity = org_person_identity(state, token(&session)?, org).await?;
    Ok(VerifiedCaller::Person(identity).library_caller())
}

fn offer(space: Uuid, role: SpaceRole, given_by: Option<Uuid>) -> SetupLinkSpaceOffer {
    SetupLinkSpaceOffer::builder()
        .space_id(space)
        .role(role)
        .given_by(given_by)
        .given_at(None)
        .build()
}

fn viewer_ceiling(space: Uuid) -> SetupLinkSpaceOffer {
    let mut offer = offer(space, SpaceRole::Contributor, None);
    offer.ceiling = Some(SpaceRole::Viewer);
    offer
}

fn held(spaces: &[SetupLinkSpace]) -> Vec<(&str, SpaceRole)> {
    spaces
        .iter()
        .map(|space| (space.slug.as_str(), space.role))
        .collect()
}

#[tokio::test]
async fn setup_link_gives_lowered_role_until_a_lead_offers_after_lowering() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team
            .space("design", &[("bob", SpaceRole::Contributor)])
            .await?;
        let launch = team
            .space("launch", &[("bob", SpaceRole::Contributor)])
            .await?;
        let bob = caller(&team.state, "bob").await?;
        let library = &team.state.library;
        for slug in ["design", "launch"] {
            change_space_member_role(library, &team.alice, slug, "bob", SpaceRole::Viewer).await?;
            leave_space(
                library,
                &bob,
                slug,
                &LeaveRecipients::default(),
                RemovalConfirmation::Confirmed,
            )
            .await?;
        }
        let alice = team.person("alice").await?;
        let older = offer(design, SpaceRole::Contributor, Some(alice));
        let mut newer = offer(launch, SpaceRole::Contributor, Some(alice));
        newer.given_at = Some((team.state.clock.now() + Duration::from_secs(60)).into());
        let link = team.give(&[older, newer]).await?;
        let accepted = team.accept("bob", &link).await?;
        assert_eq!(
            held(&accepted.spaces),
            [
                ("design", SpaceRole::Viewer),
                ("launch", SpaceRole::Contributor)
            ]
        );
        leave_space(
            library,
            &bob,
            "launch",
            &LeaveRecipients::default(),
            RemovalConfirmation::Confirmed,
        )
        .await?;
        let joined = library
            .run_retrying_write(async |write| join_space_in(write, &bob, "launch").await)
            .await?;
        assert_eq!(joined.role, SpaceRole::Contributor);
        Ok(())
    })
    .await
}
