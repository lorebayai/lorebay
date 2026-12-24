use std::sync::Arc;

use anyhow::Result;
use chrono::Utc;
use lorebay_auth::{
    AccountInbound, AuthState, NewSetupLink, SetupLinkAcceptance, SetupLinkAccepted,
    SetupLinkError, SetupLinkGiven, VerifiedCaller, accept_setup_link_in_transaction,
    accepted_spaces_in, create_setup_link, read_setup_link_in,
};
use lorebay_core::{
    ActorChannel, Caller, NewSpace, OperationWriteRecord, OrgRole, RemovalConfirmation,
    SetupLinkSpace, SetupLinkSpaceOffer, SpaceAdders, SpaceChanges, SpaceRole, SpaceRoleCapInput,
    SpaceVisibility, TenantKind, WriteOperation, add_space_member, archive_space, change_space,
    change_space_role_cap, create_space_as_owner, remove_person, remove_space_member,
};
use lorebay_database::begin_read;
use uuid::Uuid;

use super::account_deletion::org_person_identity;
use super::helpers::{
    AuthHarness, TestDatabase, change_space_member_role, create_browser_session, token,
    with_database,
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
            offer(launch, SpaceRole::Contributor, None),
        ];
        let link = team.give(&offers).await?;
        archive_space(&team.state.library, &team.alice, "retired", true).await?;
        let accepted = team.accept("dana", &link).await?;
        assert_eq!(
            held(&accepted.spaces),
            [
                ("design", SpaceRole::Viewer),
                ("launch", SpaceRole::Contributor)
            ]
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
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, None)])
            .await?;
        let (accepted, records) = team.accept_recorded("bob", &link).await?;
        assert_eq!(held(&accepted.spaces), [("design", SpaceRole::Contributor)]);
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
async fn setup_link_gives_no_space_when_lead_removed_person_and_offerer_does_not_lead() -> Result<()>
{
    with_database(async |db| {
        let team = Team::new(db).await?;
        let members = [
            ("bob", SpaceRole::Contributor),
            ("carol", SpaceRole::Contributor),
        ];
        let design = team.space("design", &members).await?;
        team.change_access("design", (None, None, Some(SpaceAdders::Contributors)))
            .await?;
        let confirmed = RemovalConfirmation::Confirmed;
        remove_space_member(
            &team.state.library,
            &team.alice,
            "design",
            "carol",
            confirmed,
        )
        .await?;
        let bob = team.person("bob").await?;
        let link = team
            .give(&[offer(design, SpaceRole::Contributor, Some(bob))])
            .await?;
        team.assert_gives_no_space("carol", &link).await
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
            .await
            .map_err(anyhow::Error::from)?;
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
    let session = create_browser_session(state, username).await?;
    let identity = org_person_identity(state, token(&session)?, "studio").await?;
    Ok(VerifiedCaller::Person(identity).library_caller())
}

fn offer(space: Uuid, role: SpaceRole, given_by: Option<Uuid>) -> SetupLinkSpaceOffer {
    SetupLinkSpaceOffer::builder()
        .space_id(space)
        .role(role)
        .given_by(given_by)
        .build()
}

fn held(spaces: &[SetupLinkSpace]) -> Vec<(&str, SpaceRole)> {
    spaces
        .iter()
        .map(|space| (space.slug.as_str(), space.role))
        .collect()
}
