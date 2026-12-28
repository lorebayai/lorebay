use anyhow::Result;
use lorebay_auth::{
    AuthState, NewSetupLink, SetupLinkAcceptance, SetupLinkAccepted, SetupLinkError,
    SetupLinkGiven, VerifiedCaller, accept_setup_link_in_transaction, accepted_spaces_in,
    create_setup_link, live_setup_link_ids_in, read_setup_link_in, setup_link_offers_in,
};
use lorebay_core::{
    ActorChannel, Caller, NewSpace, OperationWriteRecord, OrgRole, SetupLinkSpace,
    SetupLinkSpaceOffer, SpaceRole, add_space_member, archive_space, create_space_as_owner,
};
use lorebay_database::begin_read;
use uuid::Uuid;

use super::account_deletion::org_person_identity;
use super::helpers::{
    AuthHarness, TestDatabase, change_space_member_role, create_browser_session, token,
    with_database,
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
        assert_eq!(
            held(&accepted.spaces),
            [("design", SpaceRole::Viewer), ("launch", SpaceRole::Viewer)]
        );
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

fn held(spaces: &[SetupLinkSpace]) -> Vec<(&str, SpaceRole)> {
    spaces
        .iter()
        .map(|space| (space.slug.as_str(), space.role))
        .collect()
}
