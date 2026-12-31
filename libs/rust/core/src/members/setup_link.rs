use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::{DateTime, Utc};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::person_roles::returning_role;
use super::rules::save_person_member;
use super::{PersonMemberRoles, SpaceMemberError, check_space_member_add_role, parse_role};
use crate::domain::{
    emit_former_owner_returns, stored_adders, stored_joining_role, stored_visibility,
};
use crate::entity::{member, space, space_person};
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRepository, SpaceRepository, SpaceSlugRepository, active_space_holds,
};
use crate::{
    Caller, CallerError, LibraryState, SpaceAccessError, SpaceEntry, SpaceRole, SpaceVisibility,
    Write, WriteAsk, WriteOperation, WriteSubject, open_space,
};

/// A space a setup link offers, as the link stores it.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkSpaceOffer {
    pub space_id: Uuid,
    pub role: SpaceRole,
    /// The person who offered it; none makes it a default, given only while the space is Open.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_by: Option<Uuid>,
    /// When the giver made the offer, kept when it carries over on renewal.
    /// Without it, the offer cannot undo a lead's removal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub given_at: Option<DateTime<Utc>>,
    /// Caps an Open space's joining role before the person's cap applies. A named giver forbids it.
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ceiling: Option<SpaceRole>,
}

#[derive(Clone, Debug, PartialEq, Eq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkSpace {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub visibility: Option<SpaceVisibility>,
    pub role: SpaceRole,
    /// Who offered it, while they are in the organization.
    #[builder(default = None)]
    pub given_by: Option<SetupLinkGiver>,
}

#[derive(Clone, Debug, PartialEq, Eq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkGiver {
    pub id: Uuid,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetupLinkSpacesAdded {
    /// Newly added spaces, with link grants first and each group in input order.
    #[builder(default = Vec::new())]
    pub added: Vec<Uuid>,
    /// Whether a link offer was unavailable, even if a further Open grant added that space.
    #[builder(default = false)]
    pub space_unavailable: bool,
}

/// The tenant's Open spaces, by name, which a person accepting a setup link may choose.
pub async fn open_space_ids(tx: &DatabaseTransaction, tenant: Uuid) -> Result<Vec<Uuid>, DbErr> {
    SpaceRepository::builder()
        .connection(tx)
        .build()
        .open_ids_in_tenant(tenant)
        .await
}

/// Keeps the tenant's active Open spaces in input order, including spaces on a read-only hold.
pub async fn active_open_space_ids(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    ids: &[Uuid],
) -> Result<Vec<Uuid>, DbErr> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let unique: HashSet<_> = ids.iter().copied().collect();
    let active: HashSet<_> = SpaceRepository::builder()
        .connection(tx)
        .build()
        .active_open_ids_in_tenant(tenant, unique)
        .await?
        .into_iter()
        .collect();
    Ok(ids
        .iter()
        .copied()
        .filter(|id| active.contains(id))
        .collect())
}

/// Whether every offer names a space of this tenant.
pub async fn are_tenant_spaces(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    offers: &[SetupLinkSpaceOffer],
) -> Result<bool, DbErr> {
    let spaces = tenant_spaces(tx, tenant, offers).await?;
    Ok(offers
        .iter()
        .all(|offer| spaces.contains_key(&offer.space_id)))
}

/// Keeps offers in their stored order, including archived spaces and former givers.
/// Deleted tenants have no offers. Deleted or foreign spaces and offers whose giver has no
/// identity in the tenant are omitted.
pub async fn stored_setup_link_offers(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    offers: &[SetupLinkSpaceOffer],
) -> Result<Vec<SetupLinkSpaceOffer>, DbErr> {
    let spaces = tenant_spaces(tx, tenant, offers).await?;
    let in_tenant = offers
        .iter()
        .filter(|offer| spaces.contains_key(&offer.space_id));
    let giver_ids: Vec<_> = in_tenant
        .clone()
        .filter_map(|offer| offer.given_by.map(|id| id.to_string()))
        .collect();
    let givers: HashSet<_> = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&tenant.to_string(), &giver_ids)
        .await?
        .into_iter()
        .map(|person| person.id)
        .collect();
    Ok(in_tenant
        .filter(|offer| offer.given_by.is_none_or(|giver| givers.contains(&giver)))
        .copied()
        .collect())
}

/// The offered spaces an acceptance would add now, in the link's order.
/// `joiner` is the person who would get them; with none, no membership, cap or entitlement is read.
pub async fn givable_setup_link_spaces(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    tenant: Uuid,
    offers: &[SetupLinkSpaceOffer],
    joiner: Option<&Caller>,
) -> Result<Vec<SetupLinkSpace>, SpaceMemberError> {
    if offers.is_empty() {
        return Ok(Vec::new());
    }
    let person = joiner.and_then(|caller| Uuid::parse_str(&caller.person_id).ok());
    let offered = Offered::load(tx, tenant, offers, person).await?;
    let mut spaces = Vec::new();
    for grant in offered.grants(offers)? {
        if let Some(joiner) = joiner {
            let space = grant.space.id.to_string();
            let ask = WriteAsk {
                operation: WriteOperation::AddMember,
                caller: Some(joiner),
                space_id: Some(&space),
                subject: Some(WriteSubject::Person(&joiner.person_id)),
            };
            // Entitlements rule on one space at a time; there is no bulk ask.
            if state
                .preview_entitlements(tx, &ask)
                .await?
                .refusal
                .is_some()
            {
                continue;
            }
        }
        let role = grant.role.capped(offered.cap);
        spaces.push(offered.describe(grant.space, role, grant.given_by)?);
    }
    Ok(spaces)
}

/// The offered spaces the person is in, in the link's order, with the role they hold.
pub async fn held_setup_link_spaces(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    offers: &[SetupLinkSpaceOffer],
    person: Uuid,
) -> Result<Vec<SetupLinkSpace>, SpaceAccessError> {
    if offers.is_empty() {
        return Ok(Vec::new());
    }
    let offered = Offered::load(tx, tenant, offers, Some(person)).await?;
    let mut spaces = Vec::new();
    for offer in offers {
        if let (Some(space), Some(held)) = (
            offered.spaces.get(&offer.space_id),
            offered.roles.get(&(offer.space_id, person)),
        ) {
            spaces.push(offered.describe(space, parse_role(held)?, offer.given_by)?);
        }
    }
    Ok(spaces)
}

/// Adds the accepting person to each offered space that can still be given, and returns those added.
/// Refused unless this write asked the caller policy about a setup link and has since begun at
/// most the joiner's `AddPerson`; one call per write. It asks no further caller policy.
pub async fn add_setup_link_spaces_in(
    write: &mut Write<'_>,
    offers: &[SetupLinkSpaceOffer],
) -> Result<Vec<Uuid>, SpaceMemberError> {
    Ok(
        add_setup_link_and_further_spaces_in(write, offers, &[], None)
            .await?
            .added,
    )
}

/// Adds offered spaces and eligible further Open spaces, subject to the given role ceiling.
/// Call once per setup-link write after asking the caller policy. An archived sole offer suppresses
/// further spaces. A further space uses its Open joining role when the link cannot grant it.
pub async fn add_setup_link_and_further_spaces_in(
    write: &mut Write<'_>,
    offers: &[SetupLinkSpaceOffer],
    further: &[Uuid],
    ceiling: Option<SpaceRole>,
) -> Result<SetupLinkSpacesAdded, SpaceMemberError> {
    let caller = write.take_setup_link_joiner()?;
    let pending_returns = write.take_former_owner_returns();
    if offers.is_empty() && further.is_empty() {
        emit_pending_returns(write, &caller.tenant_id, pending_returns, &[]).await?;
        return Ok(SetupLinkSpacesAdded::default());
    }
    let mut all_offers = offers.to_vec();
    all_offers.extend(further.iter().map(|&space_id| SetupLinkSpaceOffer {
        space_id,
        role: SpaceRole::Viewer,
        given_by: None,
        given_at: None,
        ceiling: None,
    }));
    let (person, offered) = lock_offers(write.transaction(), &caller, &all_offers).await?;
    let mut grants = offered.grants(offers)?;
    let link_grants = grants.len();
    let only_offer_archived = offered.only_offer_archived(offers);
    let mut result = SetupLinkSpacesAdded::builder()
        .space_unavailable(
            only_offer_archived
                || offers.iter().any(|offer| {
                    !offered.in_space(offer.space_id) && !has_grant(&grants, offer.space_id)
                }),
        )
        .build();
    if !only_offer_archived {
        let further: Vec<_> = all_offers[offers.len()..]
            .iter()
            .filter(|offer| !has_grant(&grants, offer.space_id))
            .copied()
            .collect();
        grants.extend(offered.grants(&further)?);
    }
    if grants.is_empty() {
        emit_pending_returns(write, &caller.tenant_id, pending_returns, &[]).await?;
        return Ok(result);
    }
    write.begin_setup_link_spaces(&caller)?;
    for (index, mut grant) in grants.into_iter().enumerate() {
        grant.role = grant.role.capped(ceiling);
        let lapsed = offered.lapsed.get(&grant.space.id).cloned();
        if add_to_space(write, &caller, &person, &grant, lapsed).await? {
            result.added.push(grant.space.id);
        } else if index < link_grants {
            result.space_unavailable = true;
        }
    }
    let emitted =
        emit_pending_returns(write, &caller.tenant_id, pending_returns, &result.added).await?;
    if result.added.is_empty() && !emitted {
        write.finish_without_record();
    }
    Ok(result)
}

async fn lock_offers(
    tx: &DatabaseTransaction,
    caller: &Caller,
    offers: &[SetupLinkSpaceOffer],
) -> Result<(space_person::Model, Offered), SpaceMemberError> {
    let tenant = Uuid::parse_str(&caller.tenant_id).map_err(anyhow::Error::from)?;
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .lock_active_by_id(&caller.tenant_id, caller.person_id())
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    // Archiving locks member rows before the space, so take every member row at once and no space row.
    MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_spaces_in_tenant(tenant, &space_ids(offers))
        .await?;
    let offered = Offered::load(tx, tenant, offers, Some(person.id)).await?;
    Ok((person, offered))
}

async fn emit_pending_returns(
    write: &mut Write<'_>,
    _tenant: &str,
    pending: Option<(String, Uuid, Vec<Uuid>)>,
    added: &[Uuid],
) -> Result<bool, DbErr> {
    let Some((tenant, person_id, mut spaces)) = pending else {
        return Ok(false);
    };
    spaces.retain(|space_id| !added.contains(space_id));
    emit_former_owner_returns(write, &tenant, person_id, &spaces).await
}

/// An offered space the person isn't in and may be given.
struct Grant<'a> {
    space: &'a space::Model,
    role: SpaceRole,
    given_by: Option<Uuid>,
    ends_lowered: bool,
}

/// What the rule reads, loaded once for all of a link's offers.
struct Offered {
    spaces: HashMap<Uuid, space::Model>,
    held: HashSet<Uuid>,
    slugs: HashMap<Uuid, String>,
    givers: HashMap<Uuid, space_person::Model>,
    /// The active role by space and person, for the givers and the joining person.
    roles: HashMap<(Uuid, Uuid), String>,
    person: Option<Uuid>,
    cap: Option<SpaceRole>,
    /// The joining person's ended memberships, by space.
    lapsed: HashMap<Uuid, member::Model>,
}

impl Offered {
    async fn load(
        tx: &DatabaseTransaction,
        tenant: Uuid,
        offers: &[SetupLinkSpaceOffer],
        person: Option<Uuid>,
    ) -> Result<Self, DbErr> {
        let spaces = tenant_spaces(tx, tenant, offers).await?;
        let ids: Vec<_> = spaces.keys().copied().collect();
        let held = active_space_holds(tx, ids.iter().map(|space| (tenant, *space))).await?;
        let slugs = SpaceSlugRepository::builder()
            .connection(tx)
            .build()
            .current_of(&ids)
            .await?;
        let givers: BTreeSet<_> = offers.iter().filter_map(|offer| offer.given_by).collect();
        let mut accounts = givers.clone();
        accounts.extend(person);
        let accounts: Vec<_> = accounts.into_iter().collect();
        let members = MemberRepository::builder()
            .connection(tx)
            .build()
            .people_in_spaces(tenant, &ids, &accounts)
            .await?;
        let mut roles = HashMap::new();
        let mut lapsed = HashMap::new();
        for row in members {
            if row.state == "active" {
                roles.insert((row.space_id, row.account_id), row.role);
            } else if Some(row.account_id) == person {
                lapsed.insert(row.space_id, row);
            }
        }
        let accounts: Vec<_> = accounts.iter().map(Uuid::to_string).collect();
        let people: HashMap<_, _> = PersonRepository::builder()
            .connection(tx)
            .build()
            .by_ids(&tenant.to_string(), &accounts)
            .await?
            .into_iter()
            // A removed person's cap is cleared when they return.
            .filter(|row| row.removed_at.is_none())
            .map(|row| (row.id, row))
            .collect();
        let cap = person
            .and_then(|id| people.get(&id))
            .and_then(|row| row.space_role_cap.as_deref())
            .map(parse_role)
            .transpose()?;
        Ok(Self {
            spaces,
            held: held.into_keys().collect(),
            slugs: slugs
                .into_iter()
                .map(|row| (row.space_id, row.slug))
                .collect(),
            givers: people
                .into_iter()
                .filter(|(id, _)| givers.contains(id))
                .collect(),
            roles,
            person,
            cap,
            lapsed,
        })
    }

    /// The offers that may be given now, which reads and the acceptance share.
    fn grants<'a>(
        &'a self,
        offers: &[SetupLinkSpaceOffer],
    ) -> Result<Vec<Grant<'a>>, SpaceAccessError> {
        let mut grants: Vec<Grant<'a>> = Vec::new();
        for offer in offers {
            let Some(space) = self.spaces.get(&offer.space_id) else {
                continue;
            };
            if self.in_space(space.id)
                || has_grant(&grants, space.id)
                || space.state == "archived"
                || self.held.contains(&space.id)
            {
                continue;
            }
            if let Some((role, ends_lowered)) = self.role_for(space, offer)? {
                grants.push(Grant {
                    space,
                    role,
                    given_by: offer.given_by,
                    ends_lowered,
                });
            }
        }
        Ok(grants)
    }

    fn in_space(&self, space: Uuid) -> bool {
        self.person
            .is_some_and(|person| self.roles.contains_key(&(space, person)))
    }

    fn only_offer_archived(&self, offers: &[SetupLinkSpaceOffer]) -> bool {
        offers.first().is_some_and(|first| {
            offers.iter().all(|offer| offer.space_id == first.space_id)
                && self
                    .spaces
                    .get(&first.space_id)
                    .is_some_and(|space| space.state == "archived")
        })
    }

    /// The role the offer still gives in a live space, if whoever stands behind it still may.
    fn role_for(
        &self,
        space: &space::Model,
        offer: &SetupLinkSpaceOffer,
    ) -> Result<Option<(SpaceRole, bool)>, SpaceAccessError> {
        let lapsed = self.lapsed.get(&space.id);
        let removed_by_lead =
            lapsed.filter(|row| row.removed_cause.as_deref() == Some("lead_removed"));
        let Some(giver) = offer.given_by else {
            let open =
                stored_visibility(space.visibility.as_deref())? == Some(SpaceVisibility::Open);
            return Ok((open && removed_by_lead.is_none())
                .then(|| {
                    let role = stored_joining_role(&space.joining_role)?.capped(offer.ceiling);
                    returning_role(role, lapsed).map(|role| (role, false))
                })
                .transpose()?);
        };
        let held = self
            .roles
            .get(&(space.id, giver))
            .filter(|_| self.givers.contains_key(&giver));
        let Some(held) = held else {
            return Ok(None);
        };
        let held = parse_role(held)?;
        let may_add =
            check_space_member_add_role(held, stored_adders(&space.adders)?, offer.role).is_ok();
        let offer_stands = removed_by_lead.is_none_or(|row| {
            // Removal times are stored at millisecond precision.
            offer
                .given_at
                .zip(row.removed_at)
                .is_some_and(|(given, removed)| {
                    given.timestamp_millis() > removed.timestamp_millis()
                })
        });
        let ends_lowered = matches!(held, SpaceRole::Owner | SpaceRole::Admin)
            && offer
                .given_at
                .zip(lapsed.and_then(|row| row.lowered_at))
                .is_some_and(|(given, lowered)| {
                    given.timestamp_millis() > lowered.timestamp_millis()
                });
        let role = if ends_lowered {
            offer.role
        } else {
            returning_role(offer.role, lapsed)?
        };
        Ok((may_add && offer_stands).then_some((role, ends_lowered)))
    }

    fn describe(
        &self,
        space: &space::Model,
        role: SpaceRole,
        given_by: Option<Uuid>,
    ) -> Result<SetupLinkSpace, SpaceAccessError> {
        let slug = self
            .slugs
            .get(&space.id)
            .ok_or(SpaceAccessError::NotFound)?;
        let giver = given_by.and_then(|id| self.givers.get(&id)).map(|person| {
            SetupLinkGiver::builder()
                .id(person.id)
                .name(person.name.clone())
                .build()
        });
        Ok(SetupLinkSpace::builder()
            .id(space.id)
            .slug(slug.clone())
            .name(space.name.clone())
            .visibility(stored_visibility(space.visibility.as_deref())?)
            .role(role)
            .given_by(giver)
            .build())
    }
}

fn has_grant(grants: &[Grant<'_>], space: Uuid) -> bool {
    grants.iter().any(|grant| grant.space.id == space)
}

fn space_ids(offers: &[SetupLinkSpaceOffer]) -> Vec<Uuid> {
    let ids: BTreeSet<_> = offers.iter().map(|offer| offer.space_id).collect();
    ids.into_iter().collect()
}

/// The offered spaces that are live and belong to the tenant.
async fn tenant_spaces(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    offers: &[SetupLinkSpaceOffer],
) -> Result<HashMap<Uuid, space::Model>, DbErr> {
    let spaces = SpaceRepository::builder()
        .connection(tx)
        .build()
        .live_by_ids_in_tenant(tenant, space_ids(offers))
        .await?;
    Ok(spaces.into_iter().map(|space| (space.id, space)).collect())
}

/// Adds or restores the person's membership, or answers false where the server's entitlements refuse.
async fn add_to_space(
    write: &mut Write<'_>,
    caller: &Caller,
    person: &space_person::Model,
    grant: &Grant<'_>,
    lapsed: Option<member::Model>,
) -> Result<bool, SpaceMemberError> {
    let space = grant.space.id;
    open_space(write, space, SpaceEntry::Other).await?;
    let asked = write
        .allow_write(
            caller,
            WriteOperation::AddMember,
            Some(&space.to_string()),
            Some(WriteSubject::Person(caller.person_id())),
        )
        .await?;
    match asked {
        Err(CallerError::Refused(_)) => return Ok(false),
        asked => asked?,
    }
    let roles = PersonMemberRoles::of(person, grant.role)?;
    save_person_member(
        write,
        lapsed,
        (person.tenant_id, space, person.id),
        roles,
        grant.ends_lowered,
    )
    .await?;
    write.record(
        WriteOperation::AddMember,
        &caller.tenant_id,
        vec![object_refs("person", person.id, Some(space))],
    );
    Ok(true)
}
