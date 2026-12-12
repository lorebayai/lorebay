//! Runtime-provisioned accounts for disjoint tenant and shared-org account checks.

use anyhow::Result;
use typed_builder::TypedBuilder;

use crate::start::{NamespaceMode, OrgHandle, PersonHandle, RunningServer};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TwoTenants {
    pub org_a: Option<OrgHandle>,
    pub alice: PersonHandle,
    pub bob: PersonHandle,
    pub carol: PersonHandle,
    pub personal_a: OrgHandle,
    pub personal_b: OrgHandle,
    pub personal_c: OrgHandle,
}

/// Alice and Bob share the org when requested; Carol never joins it.
/// Every Personal namespace is created by that account's hosted session.
pub async fn two_tenants(server: &RunningServer) -> Result<TwoTenants> {
    let mode = server.config.mode;
    let (alice_role, bob_role) = match mode {
        NamespaceMode::OrgAndPersonal => (Some("owner"), Some("contributor")),
        NamespaceMode::PersonalOnly => (None, None),
    };
    let alice = server.host.make_person("alice", alice_role).await?;
    let bob = server.host.make_person("bob", bob_role).await?;
    let carol = server.host.make_person("carol", None).await?;
    let org_a = if mode == NamespaceMode::OrgAndPersonal {
        Some(server.host.org(&alice).await?)
    } else {
        None
    };
    Ok(TwoTenants::builder()
        .personal_a(alice.personal.clone())
        .personal_b(bob.personal.clone())
        .personal_c(carol.personal.clone())
        .org_a(org_a)
        .alice(alice)
        .bob(bob)
        .carol(carol)
        .build())
}
