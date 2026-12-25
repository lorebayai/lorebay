//! The person grants of Server admins, who are the org's admins.

use std::collections::HashMap;

use anyhow::Result;
use lorebay_auth::{AuthState, person_identities_in};
use lorebay_core::{
    OrgRole, PersonGrantChanges, PersonGrants, TenantKind, Write, change_person_grants,
    lock_tenant_for_person_change, people_in_tenant,
};
use lorebay_database::begin_read;
use uuid::Uuid;

/// An admin takes ownerless spaces first, and holds reach while the configuration turns it on;
/// anyone else holds neither.
fn role_grants(role: OrgRole, reach: bool) -> PersonGrants {
    let admin = role == OrgRole::Admin;
    PersonGrants::builder()
        .takes_ownerless(admin.then(|| "first".to_owned()))
        .reach(admin && reach)
        .build()
}

/// Gives a person the grants of their org role.
pub(crate) async fn set_person_grants(
    write: &mut Write<'_>,
    tenant_id: Uuid,
    person_id: Uuid,
    reach: bool,
) -> Result<()> {
    let tenant = tenant_id.to_string();
    // Under this lock the role read is the one the last role change left.
    lock_tenant_for_person_change(write.transaction(), &tenant).await?;
    let identities = person_identities_in(write.transaction(), tenant_id, &[person_id]).await?;
    // A Personal namespace gives no role, and holds no grants.
    let Some(&(_, Some(role))) = identities.get(&person_id) else {
        write.finish_without_record();
        return Ok(());
    };
    let grants = role_grants(role, reach);
    let changes = PersonGrantChanges::new(Some(grants.takes_ownerless))?.reach(Some(grants.reach));
    let person = person_id.to_string();
    change_person_grants(write, &tenant, TenantKind::Org, &person, changes).await?;
    Ok(())
}

/// Brings every org person's grants in line with the configuration and their role.
pub(crate) async fn set_all_person_grants(auth: &AuthState, reach: bool) -> Result<()> {
    let Some(org) = auth.org_tenant.get() else {
        return Ok(());
    };
    let tenant_id = Uuid::parse_str(org)?;
    // Core changes one person's grants in a write.
    for person_id in people_with_other_grants(auth, tenant_id, reach).await? {
        let transaction = auth.database.begin_write().await?;
        let outcome = auth
            .library
            .run_write_in_transaction(&transaction, async |write| {
                set_person_grants(write, tenant_id, person_id, reach).await
            })
            .await?;
        auth.library
            .finish_write(transaction, &outcome.records, None)
            .await?;
    }
    Ok(())
}

/// The org's people whose grants aren't those of their role, so a start writes for them alone.
async fn people_with_other_grants(
    auth: &AuthState,
    tenant_id: Uuid,
    reach: bool,
) -> Result<Vec<Uuid>> {
    let transaction = begin_read(auth.database.connection()).await?;
    let mut held = HashMap::new();
    for person in people_in_tenant(&transaction, &tenant_id.to_string()).await? {
        if person.removed_at.is_none() {
            held.insert(Uuid::parse_str(&person.id)?, person.grants);
        }
    }
    let ids: Vec<_> = held.keys().copied().collect();
    let identities = person_identities_in(&transaction, tenant_id, &ids).await?;
    transaction.commit().await?;
    Ok(identities
        .into_iter()
        .filter_map(|(person_id, (_, role))| {
            let grants = role_grants(role?, reach);
            (held.get(&person_id) != Some(&grants)).then_some(person_id)
        })
        .collect())
}
