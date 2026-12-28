use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{TimeDelta, Utc};
use lorebay_auth::{
    AccountInbound, AccountStore, AuthState, NewAccount, NewSetupLink, SetupLinkAcceptance,
    SetupLinkAccepted, SetupLinkError, SetupLinkGiven, VerifiedCaller,
    accept_setup_link_in_transaction, accepted_spaces_in, create_setup_link,
    live_setup_link_ids_in, read_setup_link_in, setup_link_offers_in,
};
use lorebay_core::{
    ActorChannel, Caller, NewSpace, OperationWriteRecord, OrgRole, RemovalConfirmation,
    SetupLinkSpace, SetupLinkSpaceOffer, SpaceAdders, SpaceChanges, SpaceRole, SpaceRoleCapInput,
    SpaceVisibility, TenantKind, WriteOperation, add_space_member, archive_space, change_space,
    change_space_role_cap, create_space_as_owner, delete_space, read_role, remove_person,
    remove_space_member,
};
use lorebay_database::begin_read;
use lorebay_http::RateLimitStore;
use lorebay_types::Secret;
use serde_json::{Value, json};
use uuid::Uuid;

use super::account_deletion::org_person_identity;
use super::helpers::{
    AuthHarness, TestDatabase, auth_request, auth_request_with_headers, change_space_member_role,
    create_browser_session, response_json, token, with_database,
};
use super::named_agents::JoinLimit;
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
        assert_eq!(
            held(&accepted.spaces),
            [("design", SpaceRole::Viewer), ("launch", SpaceRole::Viewer)]
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_adds_its_spaces_to_an_existing_person() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let link = team.give(&[viewer_ceiling(design)]).await?;
        let (accepted, records) = team.accept_recorded("bob", &link).await?;
        assert_eq!(held(&accepted.spaces), [("design", SpaceRole::Viewer)]);
        let bob = team.person("bob").await?.to_string();
        let recorded: Vec<_> = records
            .iter()
            .map(|record| {
                let actor = record.caller.as_ref().map(Caller::person_id);
                (record.operation, actor)
            })
            .collect();
        assert_eq!(recorded, [(WriteOperation::AddMember, Some(bob.as_str()))]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_live_ids_exclude_used_and_expired_links() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        team.harness.clock.set(Utc::now().into());
        let used = team.give(&[]).await?;
        team.accept("dana", &used).await?;
        let live = team.give(&[]).await?;
        let mut short = team.link(None);
        short.lifetime = Some(Duration::from_secs(1));
        let expired = create_setup_link(&team.harness.state, short).await?;
        team.harness.clock.set(expired.expires_at.into());

        let tx = begin_read(team.state.database.connection()).await?;
        let ids = [used.id, live.id, expired.id, live.id];
        let live_ids = live_setup_link_ids_in(&tx, &team.state, team.tenant, &ids).await?;
        assert_eq!(live_ids, HashSet::from([live.id]));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_live_ids_hide_links_from_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let link = team.give(&[]).await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let tenant = Uuid::parse_str(&rival.tenant.id)?;

        let tx = begin_read(team.state.database.connection()).await?;
        let ids = live_setup_link_ids_in(&tx, &team.state, tenant, &[link.id]).await?;
        assert!(ids.is_empty());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_stored_offers_keep_archived_and_omit_deleted_spaces() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let archived = viewer_ceiling(team.space("Archived", &[]).await?);
        let deleted = viewer_ceiling(team.space("Deleted", &[]).await?);
        let alice = Uuid::parse_str(&team.alice.person_id)?;
        let active = offer(
            team.space("Active", &[]).await?,
            SpaceRole::Viewer,
            Some(alice),
        );
        let link = team.give(&[archived, deleted, active]).await?;
        archive_space(&team.state.library, &team.alice, "archived", true).await?;
        archive_space(&team.state.library, &team.alice, "deleted", true).await?;
        delete_space(
            &team.state.library,
            &team.alice,
            "deleted",
            true,
            Some("Deleted"),
        )
        .await?;
        team.accept("dana", &link).await?;

        let tx = begin_read(team.state.database.connection()).await?;
        let offers = setup_link_offers_in(&tx, team.tenant, link.id).await?;
        assert_eq!(offers, [archived, active]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_stored_offers_return_not_found_in_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let link = team.give(&[]).await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let tenant = Uuid::parse_str(&rival.tenant.id)?;

        let tx = begin_read(team.state.database.connection()).await?;
        assert!(matches!(
            setup_link_offers_in(&tx, tenant, link.id).await,
            Err(SetupLinkError::NotFound)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_stored_offers_hide_givers_in_another_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let rival = make_org(&team.harness, "bob", "rival").await?;
        let giver = Uuid::parse_str(&rival.person.id)?;
        let link = team
            .give(&[offer(design, SpaceRole::Viewer, Some(giver))])
            .await?;

        let tx = begin_read(team.state.database.connection()).await?;
        assert!(
            setup_link_offers_in(&tx, team.tenant, link.id)
                .await?
                .is_empty()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_gives_no_space_to_newcomer_the_host_refuses_there() -> Result<()> {
    with_database(async |db| {
        let mut team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        let limit = Arc::new(JoinLimit::Members);
        team.harness.state = team.harness.with_entitlements(&team.harness.state, limit)?;
        team.assert_gives_no_space("dana", &link).await
    })
    .await
}

#[tokio::test]
async fn add_person_keeps_space_role_cap_when_accepting_setup_link() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let bob = team.person("bob").await?.to_string();
        team.state
            .library
            .run_write(async |write| {
                let cap = SpaceRoleCapInput::new(Some(SpaceRole::Viewer), "an administrator")?;
                let tenant = team.tenant.to_string();
                change_space_role_cap(write, &tenant, TenantKind::Org, &bob, cap, true).await
            })
            .await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        let accepted = team.accept("bob", &link).await?;
        assert_eq!(held(&accepted.spaces), [("design", SpaceRole::Viewer)]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn renewed_link_with_new_spaces_refuses_an_older_revision() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let launch = team.space("launch", &[]).await?;
        let first = team
            .give_dana(Some(vec![offer(design, SpaceRole::Contributor, None)]))
            .await?;
        team.give_dana(Some(vec![offer(launch, SpaceRole::Contributor, None)]))
            .await?;
        assert!(matches!(
            team.accept("dana", &first).await,
            Err(SetupLinkError::Changed)
        ));
        Ok(())
    })
    .await
}

#[tokio::test]
async fn renewed_link_without_spaces_keeps_them() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let first = team
            .give_dana(Some(vec![offer(design, SpaceRole::Contributor, None)]))
            .await?;
        team.give_dana(None).await?;
        let accepted = team.accept("dana", &first).await?;
        assert_eq!(held(&accepted.spaces), [("design", SpaceRole::Contributor)]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_gives_no_space_when_offerer_left_organization() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let link = team.offer_from_bob().await?;
        let bob = team.person("bob").await?.to_string();
        team.state
            .library
            .run_write(async |write| remove_person(write, &team.tenant.to_string(), &bob).await)
            .await?;
        team.assert_gives_no_space("dana", &link).await
    })
    .await
}

#[tokio::test]
async fn setup_link_gives_no_space_when_offerer_left_space() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let link = team.offer_from_bob().await?;
        let confirmed = RemovalConfirmation::Confirmed;
        remove_space_member(&team.state.library, &team.alice, "design", "bob", confirmed).await?;
        team.assert_gives_no_space("dana", &link).await
    })
    .await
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
async fn setup_link_gives_no_default_space_when_space_turned_private() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        team.change_access("design", (Some(SpaceVisibility::Private), None, None))
            .await?;
        team.assert_gives_no_space("dana", &link).await
    })
    .await
}

#[tokio::test]
async fn setup_link_brings_back_removed_person_only_on_newer_offer_that_stands() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let role = SpaceRole::Contributor;
        let members = [("bob", role), ("carol", role)];
        let design = team.space("design", &members).await?;
        let ops = team.space("ops", &members).await?;
        let launch = team.space("launch", &members).await?;
        team.change_access("ops", (None, None, Some(SpaceAdders::Contributors)))
            .await?;
        let alice = Uuid::parse_str(&team.alice.person_id)?;
        let bob = team.person("bob").await?;
        let mut earlier = offer(design, role, Some(alice));
        earlier.given_at = Some(Utc::now() - TimeDelta::hours(1));
        let confirmed = RemovalConfirmation::Confirmed;
        for slug in ["design", "ops", "launch"] {
            remove_space_member(&team.state.library, &team.alice, slug, "carol", confirmed).await?;
        }
        let mut permitted = offer(ops, role, Some(bob));
        let mut refused = offer(launch, role, Some(bob));
        permitted.given_at = Some(Utc::now() + TimeDelta::hours(1));
        refused.given_at = permitted.given_at;
        let link = team.give(&[earlier, permitted, refused]).await?;

        let accepted = team.accept("carol", &link).await?;
        assert_eq!(held(&accepted.spaces), [("ops", role)]);
        Ok(())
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

#[tokio::test]
async fn setup_link_adds_its_spaces_and_chosen_open_spaces() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let launch = team.space("launch", &[]).await?;
        let ops = team.space("ops", &[]).await?;
        let admin = (None, Some(SpaceRole::Admin), None);
        team.change_access("ops", admin).await?;
        team.space("vault", &[]).await?;
        team.make_private("vault").await?;
        let offers = [viewer_ceiling(design)];
        let link = team.give(&offers).await?;
        let code = link.code.as_ref().context("code")?.expose();
        let path = format!("/me/setup-links/by-code?code={code}");
        let read = auth_request(&team.harness.state, Method::GET, &path, Value::Null, None);
        let read = response_json(read.await?, StatusCode::OK).await?;
        assert!(read.get("spaces").is_none());
        assert_eq!(
            listed(&read["open_spaces"])?,
            [
                ("design", "contributor"),
                ("launch", "contributor"),
                ("ops", "admin")
            ]
        );
        team.assert_newcomer_joins_chosen(&link, [design, launch, ops])
            .await
    })
    .await
}

#[tokio::test]
async fn setup_link_by_code_caps_signed_in_choices() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let design = team.space("design", &[]).await?;
        let link = team.give(&[viewer_ceiling(design)]).await?;
        let code = link.code.as_ref().context("code")?.expose();
        let path = format!("/me/setup-links/by-code?code={code}");
        let session = create_browser_session(&team.state, "bob").await?;

        let response = auth_request(
            &team.harness.state,
            Method::GET,
            &path,
            Value::Null,
            Some(token(&session)?),
        )
        .await?;
        let read = response_json(response, StatusCode::OK).await?;
        assert!(read.get("spaces").is_none());
        assert_eq!(listed(&read["open_spaces"])?, [("design", "viewer")]);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn accept_refuses_chosen_space_that_is_not_open() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let vault = team.space("vault", &[]).await?;
        team.make_private("vault").await?;
        make_org(&team.harness, "carol", "other").await?;
        let carol = caller_in(&team.state, "carol", "other").await?;
        let input = NewSpace::new("far".to_owned(), None)?;
        let far = create_space_as_owner(&team.state.library, &carol, input).await?;
        let link = team.give(&[]).await?;
        let session = team.newcomer_session().await?;

        for chosen in [vault, Uuid::parse_str(&far.id)?] {
            let body = team.acceptance(&link, &[chosen])?;
            let refused = team.post_accept(token(&session)?, None, &body).await?;
            let refused = response_json(refused, StatusCode::NOT_FOUND).await?;
            assert_eq!(refused["code"], "not_found.generic");
        }

        let body = team.acceptance(&link, &[])?;
        let joined = team.post_accept(token(&session)?, None, &body).await?;
        response_json(joined, StatusCode::CREATED).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_link_offers_a_member_only_the_open_spaces_it_would_add() -> Result<()> {
    with_database(async |db| {
        let team = Team::new(db).await?;
        let bob = [("bob", SpaceRole::Contributor)];
        team.space("design", &bob).await?;
        team.space("ops", &bob).await?;
        let launch = team.space("launch", &[]).await?;
        let confirmed = RemovalConfirmation::Confirmed;
        remove_space_member(&team.state.library, &team.alice, "design", "bob", confirmed).await?;
        let link = team.give(&[]).await?;
        let session = create_browser_session(&team.state, "bob").await?;
        let bearer = token(&session)?;
        let code = link.code.as_ref().context("code")?.expose();
        let path = format!("/me/setup-links/by-code?code={code}");

        let state = &team.harness.state;
        let read = auth_request(state, Method::GET, &path, Value::Null, Some(bearer));
        let read = response_json(read.await?, StatusCode::OK).await?;

        assert_eq!(listed(&read["open_spaces"])?, [("launch", "contributor")]);
        let body = team.acceptance(&link, &[launch])?;
        let accepted = team.post_accept(bearer, None, &body).await?;
        let accepted = response_json(accepted, StatusCode::OK).await?;
        assert_eq!(accepted["spaces"], read["open_spaces"]);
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

    async fn change_access(
        &self,
        slug: &str,
        access: (
            Option<SpaceVisibility>,
            Option<SpaceRole>,
            Option<SpaceAdders>,
        ),
    ) -> Result<()> {
        let changes = SpaceChanges::with_access(None, None, None, (None, None), access)?;
        self.state
            .library
            .run_write(async |write| change_space(write, &self.alice, slug, changes).await)
            .await?;
        Ok(())
    }

    /// Signs in erin, a new account of the server that offers setup links, outside the org.
    async fn newcomer_session(&self) -> Result<Value> {
        let state = &self.harness.state;
        let accounts = self.harness.store.clone().database_accounts();
        let accounts = accounts.context("database accounts")?;
        accounts
            .bind(
                state.database.clone(),
                &state.config,
                &state.settings,
                (
                    state.clock.clone(),
                    self.harness
                        .parts
                        .get::<Arc<dyn RateLimitStore>>()
                        .context("missing RateLimitStore")?,
                ),
            )
            .await?;
        // The store holds the library weakly, so it lives to the end of this creation.
        let library = Arc::new(state.library.clone());
        accounts.bind_library(&library)?;
        let password = Secret::from("test-password".to_owned());
        let erin = NewAccount::builder()
            .username("erin")
            .email(None)
            .password(Some(password))
            .build();
        accounts.create(None, erin).await?;
        create_browser_session(state, "erin").await
    }

    async fn make_private(&self, slug: &str) -> Result<()> {
        let private = (Some(SpaceVisibility::Private), None, None);
        self.change_access(slug, private).await
    }

    fn acceptance(&self, link: &SetupLinkGiven, spaces: &[Uuid]) -> Result<Value> {
        let code = link.code.as_ref().context("code")?.expose();
        Ok(
            json!({"setup_link": link.id, "revision": link.revision, "code": code,
            "spaces": spaces}),
        )
    }

    async fn post_accept(&self, bearer: &str, key: Option<&str>, body: &Value) -> Result<Response> {
        let request = (Method::POST, "/namespaces/studio/people");
        let headers: Vec<_> = key
            .map(|key| ("Idempotency-Key", key))
            .into_iter()
            .collect();
        let state = &self.harness.state;
        auth_request_with_headers(state, request, body.clone(), Some(bearer), &headers).await
    }

    /// A newcomer accepts, choosing the link's own space and two others, then repeats the request.
    async fn assert_newcomer_joins_chosen(
        &self,
        link: &SetupLinkGiven,
        chosen: [Uuid; 3],
    ) -> Result<()> {
        let session = self.newcomer_session().await?;
        let (bearer, key) = (token(&session)?, Uuid::now_v7().to_string());
        let body = self.acceptance(link, &chosen)?;
        let first = self.post_accept(bearer, Some(&key), &body).await?;
        let first = response_json(first, StatusCode::CREATED).await?;
        let mut spaces = listed(&first["spaces"])?;
        assert_eq!(spaces.remove(0), ("design", "viewer"));
        spaces.sort_unstable();
        assert_eq!(spaces, [("launch", "contributor"), ("ops", "admin")]);
        self.assert_roles(&first["person"]["id"], chosen).await?;

        let repeat = self.post_accept(bearer, Some(&key), &body).await?;
        let repeat = response_json(repeat, StatusCode::CREATED).await?;
        assert_eq!(repeat["spaces"], first["spaces"]);
        let fewer = self.acceptance(link, &chosen[..2])?;
        let other = self.post_accept(bearer, Some(&key), &fewer).await?;
        let other = response_json(other, StatusCode::UNPROCESSABLE_ENTITY).await?;
        assert_eq!(other["code"], "idempotency.key_reused");
        Ok(())
    }

    async fn assert_roles(&self, person: &Value, spaces: [Uuid; 3]) -> Result<()> {
        let person = person.as_str().context("person")?;
        let read = begin_read(self.state.database.connection()).await?;
        let mut roles = Vec::new();
        for space in spaces {
            roles.push(read_role(&read, person, &space.to_string()).await?);
        }
        read.commit().await?;
        let expected = [SpaceRole::Viewer, SpaceRole::Contributor, SpaceRole::Admin];
        assert_eq!(roles, expected.map(Some));
        Ok(())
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

    /// Gives or renews dana's link by address, which only an account that proved it may take.
    async fn give_dana(&self, spaces: Option<Vec<SetupLinkSpaceOffer>>) -> Result<SetupLinkGiven> {
        let address = "dana@example.com";
        AccountInbound::new(self.harness.state.clone())
            .change_account_email(self.account("dana").await?, address, Utc::now())
            .await?;
        let mut link = self.link(spaces);
        link.email = Some(address.to_owned());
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
        Ok(self.accept_recorded(username, link).await?.0)
    }

    async fn accept_recorded(
        &self,
        username: &str,
        link: &SetupLinkGiven,
    ) -> Result<(SetupLinkAccepted, Vec<OperationWriteRecord>), SetupLinkError> {
        let state = &self.harness.state;
        let request = SetupLinkAcceptance::builder()
            .account_id(self.account(username).await?)
            .tenant_id(self.tenant)
            .link(link.id)
            .revision(link.revision)
            .code(link.code.clone())
            .channel(ActorChannel::Web)
            .build();
        let tx = state
            .database
            .begin_write()
            .await
            .map_err(anyhow::Error::from)?;
        let outcome = accept_setup_link_in_transaction(state, &tx, request).await?;
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        Ok((outcome.value, outcome.records))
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

/// Each listed space's slug and role.
fn listed(spaces: &Value) -> Result<Vec<(&str, &str)>> {
    spaces
        .as_array()
        .context("spaces")?
        .iter()
        .map(|space| {
            let slug = space["slug"].as_str().context("slug")?;
            Ok((slug, space["role"].as_str().context("role")?))
        })
        .collect()
}

fn held(spaces: &[SetupLinkSpace]) -> Vec<(&str, SpaceRole)> {
    spaces
        .iter()
        .map(|space| (space.slug.as_str(), space.role))
        .collect()
}
