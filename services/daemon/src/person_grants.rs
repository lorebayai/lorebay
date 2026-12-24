//! The person grants of Server admins, who are the org's admins.

use anyhow::Result;
use lorebay_auth::{AuthState, person_identities_in};
use lorebay_core::{
    OrgRole, PersonGrantChanges, TenantKind, Write, change_person_grants,
    lock_tenant_for_person_change, people_in_tenant,
};
use uuid::Uuid;

/// Gives a person the grants of their org role: an admin takes ownerless spaces first, and holds
/// reach while the configuration turns it on; anyone else holds neither.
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
    let admin = role == OrgRole::Admin;
    let changes = PersonGrantChanges::new(Some(admin.then(|| "first".to_owned())))?
        .reach(Some(admin && reach));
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
    let people = people_in_tenant(auth.database.connection(), org).await?;
    // Core changes one person's grants in a write.
    for person in people.iter().filter(|person| person.removed_at.is_none()) {
        let person_id = Uuid::parse_str(&person.id)?;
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
