use crate::domain::stored::require_stored_id;
use crate::repository::{MemberRepository, PersonRepository};
use crate::{Membership, MembershipPage, OperationHandle, SpaceRole, TenantError};

pub use crate::repository::SpaceMemberCounts;
pub use create_space::{create_space_as_owner, create_space_as_owner_in};
pub use departure::{
    PersonControlLock, PersonDeparturePreview, PrivateAgentWorkPreview, PrivateGoalsPreview,
    PrivateRequestsPreview, PrivateSpaceOwnersPreview, SpaceOwnersPreview, SpacePassingGoalPreview,
    SpacePassingRequestsPreview, SpaceWithdrawnRequestsPreview, check_person_goal_departure,
    check_person_goal_departure_read, lock_person_control_change, preview_person_departure,
    preview_person_departure_in,
};
pub use host_checks::{check_may_add_to_space, read_roles_in_spaces};
pub use join::{join_space_at_in, join_space_in, resolve_person_join_space};
pub(crate) use join::{
    may_join_open, person_join_target, save_joining_person, sponsor_may_join_open,
};
pub use leave::{LeaveRecipients, leave_space, leave_space_in, resolve_leave_space};
pub(crate) use leave::{
    ResolvedRecipients, apply_leave_member, leave_preview, lock_and_validate_leave,
    resolve_leave_recipients,
};
pub use reach::{ReachJoin, join_space_as_owner_in};
pub use rules::{
    AgentMemberTarget, AgentRemovalPreview, MemberAddition, MemberPreviewKind,
    MemberRemovalPreview, PassingGoalPreview, PassingRequestsPreview, PreviewPerson,
    RemovalConfirmation, SpaceMember, SpaceMemberAgent, SpaceMemberAgentIdentity,
    SpaceMemberAgentState, SpaceMemberError, SpaceMemberFilters, SpaceMemberFormer,
    SpaceMemberGroup, SpaceMemberKind, SpaceMemberPerson, SpaceMembersPage, add_space_member,
    add_space_member_at_in, add_space_member_in, change_agent_member_role,
    change_agent_member_role_confirmed_in, change_agent_member_role_in,
    change_space_member_role_in, check_space_member_add_role, list_space_members,
    preview_add_member, read_role, read_space_agent_member, read_space_member, remove_space_member,
    remove_space_member_for_host, remove_space_member_in, resolve_add_member_space,
    resolve_space_agent_member, resolve_tenant_person_id,
};
pub(crate) use rules::{
    MemberWorkLock, active_sponsor_role, add_member, authorize_add_member_repeat,
    change_agent_role, change_member_role, check_adder, check_agent_role_cap, eligible_addition,
    find_agent_member, keep_an_owner, lock_person_member_work, may_add_people_to, may_change_role,
    removal_preview, remove_member,
};
pub use setup_link::{
    SetupLinkGiver, SetupLinkSpace, SetupLinkSpaceOffer, SetupLinkSpacesAdded,
    active_open_space_ids, add_setup_link_and_further_spaces_in, add_setup_link_spaces_in,
    are_tenant_spaces, givable_setup_link_spaces, held_setup_link_spaces, open_space_ids,
    stored_setup_link_offers,
};

/// Reads one person's memberships in a live tenant.
pub async fn read_memberships(
    handle: OperationHandle<'_>,
    request: MembershipPage<'_>,
) -> anyhow::Result<Vec<Membership>> {
    handle.check_live_tenant(request.tenant_id).await?;
    if PersonRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(request.tenant_id, request.person_id)
        .await
        .map_err(TenantError::from)?
        .is_none()
    {
        return Ok(Vec::new());
    }
    if let Some(position) = request.after {
        require_stored_id(position.space_id)?;
    }
    let rows = MemberRepository::builder()
        .token_space(request.token_space)
        .connection(handle.transaction())
        .build()
        .person_membership_page(request)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Membership {
                space_id: row.space_id.to_string(),
                joined_at: row.created_at.timestamp_millis(),
                role: SpaceRole::try_from(row.role.as_str())?,
            })
        })
        .collect()
}

mod create_space;
mod facts;
pub(crate) use facts::{AgentCounts, MemberFacts};
mod host_checks;
mod join;
mod leave;
mod person_roles;
mod reach;
mod rules;
mod setup_link;

mod departure;
pub(crate) use departure::{
    assign_owners, depart_memberships, goal_departure_roster, goal_departure_roster_in,
    successor_people,
};
pub(crate) use person_roles::{PersonMemberRoles, parse_role};
