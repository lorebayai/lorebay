use std::collections::{BTreeMap, BTreeSet};

use lorebay_messages::{Message, Value, message};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::json;
use thiserror::Error;
use uuid::Uuid;

use super::agent_departure::{
    ReadableDepartureWork, agent_removal_previews, departure_work_readable,
    end_sponsored_work_in_spaces,
};
use super::confirmation::{
    Confirmation, ConfirmationFacts, ConfirmationOperation, ConfirmationTarget, SpaceRoleCapFacts,
};
use super::preview_passing_goals;
use super::request_routing::{
    PassingPlan, PlannedRoster, pass_ineligible_requests, preview_passing_requests,
};
use super::space_state::{SpaceEntry, open_locked_space};
use super::stored::{require_stored_id, stored_time};
use super::task_offers::end_lost_keeping;
use crate::entity::{member, space, space_person};
use crate::members::{
    PersonMemberRoles, RemovalConfirmation, assign_owners, parse_role, successor_people,
};
use crate::messages;
use crate::operation::object_refs;
use crate::repository::{
    GoalRepository, MemberRepository, PersonRepository, SpaceRepository, active_space_holds,
};
use crate::{
    AgentMembershipEffect, AgentRemovalPreview, CallerError, PassingGoalPreview,
    PassingRequestsPreview, Person, Preview, PreviewPerson, Refusal, SpaceRole, TenantError,
    TenantKind, Write, WriteAsk, WriteOperation, WriteSubject, lock_sponsor_work,
    lock_tenant_for_person_change, preview_sponsored_agent_departures,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SpaceRoleCap {
    pub role: SpaceRole,
    pub set_by: String,
}

impl SpaceRoleCap {
    pub(crate) fn from_stored(role: Option<&str>, set_by: Option<&str>) -> Option<Self> {
        Some(Self {
            role: SpaceRole::try_from(role?).ok()?,
            set_by: set_by?.to_owned(),
        })
    }

    pub(crate) fn of(person: &space_person::Model) -> Option<Self> {
        Self::from_stored(
            person.space_role_cap.as_deref(),
            person.space_role_cap_set_by.as_deref(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct SpaceRoleCapInput {
    pub cap: Option<SpaceRole>,
    pub set_by: String,
}

impl SpaceRoleCapInput {
    pub fn new(cap: Option<SpaceRole>, set_by: impl AsRef<str>) -> Result<Self, SpaceRoleCapError> {
        let set_by = set_by.as_ref().trim();
        if set_by.is_empty() || set_by.chars().any(char::is_control) {
            return Err(SpaceRoleCapError::Invalid {
                field: "set_by",
                detail: message!(messages, "core-validation-failed-space-role-cap-setter"),
            });
        }
        Ok(Self {
            cap,
            set_by: set_by.to_owned(),
        })
    }
}

#[derive(Clone, Debug)]
pub struct CappedSpaceRole {
    pub space_id: String,
    pub space_name: String,
    pub role: SpaceRole,
    pub capped: SpaceRole,
}

#[derive(Clone, Debug)]
pub struct SpaceRoleCapResult {
    pub person: Person,
    pub spaces: Vec<CappedSpaceRole>,
}

#[derive(Clone, Debug)]
pub struct CappedSpacePreview {
    pub space_id: String,
    pub space_name: String,
    pub from: SpaceRole,
    pub to: SpaceRole,
    pub new_owners: Vec<PreviewPerson>,
    pub goals: Vec<PassingGoalPreview>,
    pub agents: Vec<AgentRemovalPreview>,
    pub requests: Vec<PassingRequestsPreview>,
    pub requests_withdrawn: u64,
}

#[derive(Clone, Debug)]
pub struct SpaceRoleCapPreview {
    pub person_name: String,
    pub spaces: Vec<CappedSpacePreview>,
    pub lines: Vec<Message>,
    pub refusal: Option<Refusal>,
    pub confirmation: String,
}

#[derive(Debug, Error)]
pub enum SpaceRoleCapError {
    #[error(transparent)]
    Access(#[from] crate::SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", detail.english())]
    Invalid {
        field: &'static str,
        detail: Message,
    },
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    Preview(Box<SpaceRoleCapPreview>),
    #[error("{}", self.message().english())]
    PreviewChanged(Box<SpaceRoleCapPreview>),
    #[error(transparent)]
    Tenant(#[from] TenantError),
}

impl SpaceRoleCapError {
    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Invalid { detail, .. } => detail.clone(),
            Self::NotFound => message!(messages, "person-not-found"),
            Self::Preview(_) => message!(messages, "core-validation-failed-space-role-cap-confirm"),
            Self::PreviewChanged(_) => message!(messages, "core-preview-changed"),
            Self::Tenant(error) => error.message(),
        }
    }
}

/// Sets or lifts an org person's cap, with confirmation before any membership changes.
/// `reader` is the person shown the preview: agents' work is titled only in spaces they may read.
/// `None` or a reader of another tenant lists no work; confirmed calls must pass the same reader used for the preview.
#[expect(
    clippy::too_many_arguments,
    reason = "a host supplies the namespace kind, person, preview reader and confirmation"
)]
pub async fn change_space_role_cap(
    write: &mut Write<'_>,
    tenant: &str,
    kind: TenantKind,
    person: &str,
    reader: Option<&crate::Caller>,
    input: SpaceRoleCapInput,
    confirm: RemovalConfirmation,
) -> Result<SpaceRoleCapResult, SpaceRoleCapError> {
    write.begin_person_host_change(WriteOperation::ChangeSpaceRoleCap, tenant, person)?;
    let input = checked_cap_input(write, kind, input)?;
    let host_preview = ask_entitlements(write, tenant, person, input.cap, &confirm).await?;

    let transaction = write.transaction();
    lock_tenant_for_person_change(transaction, tenant).await?;
    let people_repository = PersonRepository::builder().connection(transaction).build();
    let mut person = people_repository
        .lock_by_id(tenant, person)
        .await?
        .filter(|person| person.removed_at.is_none())
        .ok_or(SpaceRoleCapError::NotFound)?;
    let before = SpaceRoleCap::of(&person);
    let after = input.cap.map(|role| SpaceRoleCap {
        role,
        set_by: input.set_by,
    });
    person.space_role_cap = after.as_ref().map(|cap| cap.role.as_str().to_owned());
    person.space_role_cap_set_by = after.as_ref().map(|cap| cap.set_by.clone());

    let change = plan_cap_change(write, tenant, &person).await?;
    verify_cap_confirmation(
        write,
        tenant,
        (&person, reader),
        (&change, host_preview, &confirm),
    )
    .await?;
    if before == after {
        write.finish_person_unchanged(tenant, &person.id.to_string());
    } else {
        apply_change(write, tenant, &person, &change).await?;
        let mut model = person.into_active_model();
        model.space_role_cap = Set(after.as_ref().map(|cap| cap.role.as_str().to_owned()));
        model.space_role_cap_set_by = Set(after.as_ref().map(|cap| cap.set_by.clone()));
        person = PersonRepository::builder()
            .connection(write.transaction())
            .build()
            .update(model)
            .await?;
        record_space_role_cap(write, &person, before.as_ref(), after.as_ref());
    }
    Ok(SpaceRoleCapResult {
        person: person.into(),
        spaces: change
            .spaces
            .into_iter()
            .filter_map(ChangedSpace::capped_role)
            .collect(),
    })
}

fn checked_cap_input(
    write: &Write<'_>,
    kind: TenantKind,
    input: SpaceRoleCapInput,
) -> Result<SpaceRoleCapInput, SpaceRoleCapError> {
    if kind == TenantKind::Personal {
        return Err(SpaceRoleCapError::Invalid {
            field: "person",
            detail: message!(messages, "core-validation-failed-space-role-cap-person"),
        });
    }
    let input = SpaceRoleCapInput::new(input.cap, input.set_by)?;
    let count = |value: usize| Value::Count(i64::try_from(value).unwrap_or(i64::MAX));
    crate::check_length(&input.set_by, write.state().settings().core.texts.name).map_err(
        |over| SpaceRoleCapError::Invalid {
            field: "set_by",
            detail: message!(
                messages,
                "core-validation-failed-too-many-chars",
                max = count(over.limit),
                actual = count(over.actual)
            ),
        },
    )?;
    Ok(input)
}

pub(super) fn record_space_role_cap(
    write: &mut Write<'_>,
    person: &space_person::Model,
    before: Option<&SpaceRoleCap>,
    after: Option<&SpaceRoleCap>,
) {
    write.record_metadata(
        WriteOperation::ChangeSpaceRoleCap,
        &person.tenant_id.to_string(),
        vec![object_refs("person", person.id, None)],
        BTreeMap::from([
            ("before".to_owned(), json!({"space_role_cap": before})),
            ("after".to_owned(), json!({"space_role_cap": after})),
        ]),
    );
}

struct CapChange {
    spaces: Vec<ChangedSpace>,
    roster: Vec<member::Model>,
    people: Vec<space_person::Model>,
}

struct ChangedSpace {
    member: member::Model,
    name: String,
    archived: bool,
    from: SpaceRole,
    roles: PersonMemberRoles,
    successors: Vec<Uuid>,
}

impl ChangedSpace {
    fn lowered(&self) -> bool {
        self.roles.authorized().rank() < self.from.rank()
    }

    fn capped_role(self) -> Option<CappedSpaceRole> {
        let role = self.roles.own();
        let capped = self.roles.authorized();
        (role != capped).then(|| CappedSpaceRole {
            space_id: self.member.space_id.to_string(),
            space_name: self.name,
            role,
            capped,
        })
    }
}

async fn ask_entitlements(
    write: &Write<'_>,
    tenant: &str,
    person: &str,
    cap: Option<SpaceRole>,
    confirm: &RemovalConfirmation,
) -> Result<Option<Preview>, SpaceRoleCapError> {
    let ask = WriteAsk {
        operation: WriteOperation::ChangeSpaceRoleCap,
        caller: None,
        space_id: None,
        subject: Some(WriteSubject::SpaceRoleCap {
            tenant_id: tenant,
            person_id: person,
            cap,
        }),
    };
    match confirm {
        RemovalConfirmation::Preview => Ok(Some(write.preview_server_write(&ask).await?)),
        RemovalConfirmation::Confirmed(_) => {
            write.allow_server_write(&ask).await??;
            Ok(Some(write.preview_server_write(&ask).await?))
        }
        RemovalConfirmation::Approved => {
            write.allow_server_write(&ask).await??;
            Ok(None)
        }
    }
}

async fn verify_cap_confirmation(
    write: &Write<'_>,
    tenant: &str,
    (person, reader): (&space_person::Model, Option<&crate::Caller>),
    (change, host_preview, confirm): (&CapChange, Option<Preview>, &RemovalConfirmation),
) -> Result<(), SpaceRoleCapError> {
    match confirm {
        RemovalConfirmation::Preview => {
            let host_preview = host_preview.unwrap_or_default();
            Err(SpaceRoleCapError::Preview(Box::new(
                preview_change(write, tenant, (person, reader), change, host_preview).await?,
            )))
        }
        RemovalConfirmation::Confirmed(token) => {
            lock_cap_sponsor_work(write, person, change).await?;
            let host_preview = host_preview.unwrap_or_default();
            let preview =
                preview_change(write, tenant, (person, reader), change, host_preview).await?;
            let expected = space_role_cap_confirmation(tenant, (person.id, reader), &preview)?;
            if !Confirmation::verify(token, &expected) {
                return Err(SpaceRoleCapError::PreviewChanged(Box::new(preview)));
            }
            Ok(())
        }
        RemovalConfirmation::Approved => Ok(()),
    }
}

async fn lock_cap_sponsor_work(
    write: &Write<'_>,
    person: &space_person::Model,
    change: &CapChange,
) -> Result<(), SpaceRoleCapError> {
    let lowered_spaces: Vec<Uuid> = change
        .spaces
        .iter()
        .filter(|space| space.lowered())
        .map(|space| space.member.space_id)
        .collect();
    if lowered_spaces.is_empty() {
        return Ok(());
    }
    let viewer_spaces: BTreeSet<Uuid> = change
        .spaces
        .iter()
        .filter(|space| {
            space.lowered() && !space.archived && space.roles.authorized() == SpaceRole::Viewer
        })
        .map(|space| space.member.space_id)
        .collect();
    let (owned, sponsored, agents) = load_cap_sponsor_targets(
        write.transaction(),
        person.id,
        &lowered_spaces,
        &viewer_spaces,
    )
    .await?;
    let member_ids: Vec<Uuid> = change
        .spaces
        .iter()
        .filter(|space| lowered_spaces.contains(&space.member.space_id))
        .map(|space| space.member.id)
        .chain(sponsored.iter().map(|row| row.id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    lock_sponsor_work(
        write,
        (&lowered_spaces, &agents),
        &member_ids,
        (person.id, &[], &owned),
        |space, _| viewer_spaces.contains(&space),
    )
    .await
    .map_err(SpaceRoleCapError::from)
}

async fn load_cap_sponsor_targets(
    tx: &DatabaseTransaction,
    person_id: Uuid,
    lowered_spaces: &[Uuid],
    viewer_spaces: &BTreeSet<Uuid>,
) -> Result<(Vec<Uuid>, Vec<member::Model>, Vec<Uuid>), SpaceRoleCapError> {
    let owned: Vec<Uuid> = GoalRepository::builder()
        .connection(tx)
        .build()
        .owned_in_spaces_read(lowered_spaces, &[person_id])
        .await?
        .into_iter()
        .map(|row| row.id)
        .collect();
    let viewer_list: Vec<Uuid> = viewer_spaces.iter().copied().collect();
    let sponsored = if viewer_list.is_empty() {
        Vec::new()
    } else {
        MemberRepository::builder()
            .connection(tx)
            .build()
            .current_agents_in_spaces(&viewer_list, None, Some(person_id))
            .await?
    };
    let agents: Vec<Uuid> = sponsored
        .iter()
        .filter_map(|row| row.agent_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok((owned, sponsored, agents))
}

async fn plan_cap_change(
    write: &Write<'_>,
    tenant: &str,
    person: &space_person::Model,
) -> Result<CapChange, SpaceRoleCapError> {
    let transaction = write.transaction();
    let repository = MemberRepository::builder().connection(transaction).build();
    let mut ids: Vec<_> = repository
        .memberships(&person.id.to_string())
        .await?
        .into_iter()
        .map(|member| member.space_id)
        .collect();
    ids.sort_unstable();
    repository.lock_spaces(&ids).await?;
    let roster = repository.active_in_spaces(tenant, &ids).await?;
    let people = PersonRepository::builder()
        .connection(transaction)
        .build()
        .all(tenant)
        .await?;
    let mut space_rows = cap_space_rows(transaction, &ids).await?;
    let holds = active_space_holds(
        transaction,
        space_rows.values().map(|space| (space.tenant_id, space.id)),
    )
    .await?;
    let mut spaces = Vec::new();
    for (id, members) in roster
        .chunk_by(|a, b| a.space_id == b.space_id)
        .filter_map(|members| members.first().map(|member| (member.space_id, members)))
    {
        let Some(member) = members.iter().find(|member| member.account_id == person.id) else {
            continue;
        };
        let space = space_rows
            .remove(&id)
            .ok_or_else(|| DbErr::Type("Missing space for membership".into()))?;
        open_locked_space(write, tenant, &space, holds.get(&id), SpaceEntry::Other)
            .map_err(anyhow::Error::from)?;
        let from = parse_role(&member.role)?;
        let roles = roles_under_cap(person, member)?;
        let successors = if from == SpaceRole::Owner && roles.authorized() != SpaceRole::Owner {
            successor_people(&members.iter().collect::<Vec<_>>(), &people, person.id)
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        spaces.push(ChangedSpace {
            member: member.clone(),
            name: space.name,
            archived: space.state == "archived",
            from,
            roles,
            successors,
        });
    }
    Ok(CapChange {
        spaces,
        roster,
        people,
    })
}

fn roles_under_cap(
    person: &space_person::Model,
    member: &member::Model,
) -> Result<PersonMemberRoles, DbErr> {
    if member.through_reach {
        PersonMemberRoles::of_reach_join(person)
    } else {
        PersonMemberRoles::of(person, parse_role(&member.own_role)?)
    }
}

async fn cap_space_rows(
    transaction: &DatabaseTransaction,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, space::Model>, DbErr> {
    Ok(SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_ids(ids.iter().map(ToString::to_string).collect())
        .await?
        .into_iter()
        .map(|space| (space.id, space))
        .collect())
}

async fn preview_change(
    write: &Write<'_>,
    tenant: &str,
    (person, reader): (&space_person::Model, Option<&crate::Caller>),
    change: &CapChange,
    host: Preview,
) -> Result<SpaceRoleCapPreview, SpaceRoleCapError> {
    // Goals come before agents' work, so a list takes its locks in the write's order.
    let mut goals = preview_cap_goals(write, tenant, person.id, change).await?;
    let viewer_spaces = change
        .spaces
        .iter()
        .filter(|space| {
            space.lowered() && !space.archived && space.roles.authorized() == SpaceRole::Viewer
        })
        .map(|space| space.member.space_id)
        .collect::<Vec<_>>();
    let readable = departure_work_readable(write, tenant, reader, &viewer_spaces)
        .await
        .map_err(anyhow::Error::from)?;
    let now = write.pick_now().await?;
    let mut spaces = Vec::new();
    let person_id = person.id.to_string();
    for space in &change.spaces {
        let to = space.roles.authorized();
        if to == space.from {
            continue;
        }
        let space_id = space.member.space_id;
        let preview = if space.lowered() {
            let space_goals = goals.remove(&space_id).unwrap_or_default();
            preview_lowered_space(
                write,
                (
                    tenant,
                    &person_id,
                    person.id,
                    readable.get(&space_id).copied().unwrap_or_default(),
                ),
                space,
                (&change.people, space_goals),
                now,
            )
            .await?
        } else {
            preview_raised_space(write, person.id, space).await?
        };
        spaces.push(preview);
    }
    let mut preview = SpaceRoleCapPreview {
        person_name: person.name.clone(),
        spaces,
        lines: host.lines,
        refusal: host.refusal,
        confirmation: String::new(),
    };
    preview.confirmation =
        space_role_cap_confirmation(tenant, (person.id, reader), &preview)?.encode()?;
    Ok(preview)
}

fn space_role_cap_confirmation(
    tenant: &str,
    (person, reader): (Uuid, Option<&crate::Caller>),
    preview: &SpaceRoleCapPreview,
) -> anyhow::Result<Confirmation> {
    let reader = reader
        .filter(|caller| caller.tenant_id == tenant)
        .map(|caller| require_stored_id(&caller.person_id))
        .transpose()?;
    Ok(Confirmation {
        operation: ConfirmationOperation::ChangeSpaceRoleCap,
        target: ConfirmationTarget::OrgPerson {
            tenant: require_stored_id(tenant)?,
            person,
            reader,
        },
        facts: ConfirmationFacts::SpaceRoleCap(SpaceRoleCapFacts::capture(preview)?),
    })
}

async fn preview_lowered_space(
    write: &Write<'_>,
    (tenant, person_id, person, readable): (&str, &str, Uuid, ReadableDepartureWork),
    space: &ChangedSpace,
    (people, goals): (&[space_person::Model], Vec<PassingGoalPreview>),
    now: chrono::DateTime<chrono::Utc>,
) -> Result<CappedSpacePreview, SpaceRoleCapError> {
    let space_id = space.member.space_id;
    let to = space.roles.authorized();
    let (agents, withdrawn) = if !space.archived && to == SpaceRole::Viewer {
        preview_sponsored_agent_departures(
            write,
            tenant,
            (person_id, readable),
            (space_id, AgentMembershipEffect::Keep, None),
            now,
        )
        .await
        .map_err(anyhow::Error::from)?
    } else {
        Default::default()
    };
    let (promotions, new_owners) = preview_owners(&space.successors, people)?;
    let (requests, requests_withdrawn) = if space.archived {
        (Vec::new(), 0)
    } else {
        preview_passing_requests(
            (write, now),
            tenant,
            space_id,
            (
                person,
                PassingPlan::Automatic {
                    cause: "role_changed",
                    preferred: None,
                },
            ),
            (
                &withdrawn,
                PlannedRoster::Lowered {
                    to,
                    new_owners: &promotions,
                },
                &[],
            ),
        )
        .await
        .map_err(anyhow::Error::from)?
    };
    Ok(CappedSpacePreview {
        space_id: space_id.to_string(),
        space_name: space.name.clone(),
        from: space.from,
        to,
        new_owners,
        goals,
        agents,
        requests,
        requests_withdrawn,
    })
}

async fn preview_raised_space(
    write: &Write<'_>,
    person: Uuid,
    space: &ChangedSpace,
) -> Result<CappedSpacePreview, SpaceRoleCapError> {
    let space_id = space.member.space_id;
    let to = space.roles.authorized();
    let agents = if !space.archived && space.from == SpaceRole::Viewer {
        let rows = MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .active_agents_for_sponsor(space_id, person)
            .await?;
        let new_cap = Some(to.for_agent());
        let mut writable = Vec::new();
        for row in rows {
            if parse_role(&row.role)?.capped(new_cap) != SpaceRole::Viewer {
                writable.push(row);
            }
        }
        let mut agents: Vec<_> = agent_removal_previews(&writable).into_values().collect();
        agents.sort_by(|a, b| (&a.agent_name, &a.agent_id).cmp(&(&b.agent_name, &b.agent_id)));
        agents
    } else {
        Vec::new()
    };
    Ok(CappedSpacePreview {
        space_id: space_id.to_string(),
        space_name: space.name.clone(),
        from: space.from,
        to,
        new_owners: Vec::new(),
        goals: Vec::new(),
        agents,
        requests: Vec::new(),
        requests_withdrawn: 0,
    })
}

async fn preview_cap_goals(
    write: &Write<'_>,
    tenant: &str,
    person: Uuid,
    change: &CapChange,
) -> Result<BTreeMap<Uuid, Vec<PassingGoalPreview>>, SpaceRoleCapError> {
    let mut goals = BTreeMap::new();
    for space in change.spaces.iter().filter(|space| space.lowered()) {
        let space_id = space.member.space_id;
        let (promotions, _) = preview_owners(&space.successors, &change.people)?;
        let lowered = PlannedRoster::Lowered {
            to: space.roles.authorized(),
            new_owners: &promotions,
        };
        let departing = (person, None);
        let passing = preview_passing_goals(write, tenant, space_id, departing, lowered).await?;
        goals.insert(space_id, passing);
    }
    Ok(goals)
}

type PreviewOwners = (Vec<(Uuid, SpaceRole)>, Vec<PreviewPerson>);

fn preview_owners(ids: &[Uuid], people: &[space_person::Model]) -> Result<PreviewOwners, DbErr> {
    let mut promotions = Vec::new();
    let mut owners = Vec::new();
    for id in ids {
        let person = people
            .iter()
            .find(|person| person.id == *id)
            .ok_or_else(|| DbErr::Type("Missing successor person".into()))?;
        let role = PersonMemberRoles::of(person, SpaceRole::Owner)?.authorized();
        promotions.push((*id, role));
        if role == SpaceRole::Owner {
            owners.push(PreviewPerson {
                id: id.to_string(),
                username: person.username.clone(),
                name: person.name.clone(),
            });
        }
    }
    Ok((promotions, owners))
}

async fn apply_change(
    write: &mut Write<'_>,
    tenant: &str,
    person: &space_person::Model,
    change: &CapChange,
) -> Result<(), SpaceRoleCapError> {
    let now = stored_time(write.now_millis()?)?;
    let mut updates = Vec::new();
    let mut changed_spaces = Vec::new();
    let mut promotions = Vec::new();
    let mut lowered = Vec::new();
    let mut viewer_spaces = BTreeMap::new();
    let mut goal_spaces = Vec::new();
    for space in &change.spaces {
        let space_id = space.member.space_id;
        if space.roles.authorized() != space.from {
            updates.push((space.member.id, space.roles));
            changed_spaces.push(space_id);
        }
        promotions.extend(space.successors.iter().map(|&id| (space_id, id)));
        if space.lowered() {
            goal_spaces.push(space_id);
        }
        if !space.archived && space.lowered() {
            lowered.push(space_id);
            if space.roles.authorized() == SpaceRole::Viewer {
                viewer_spaces.insert(space_id, space.name.as_str());
            }
        }
    }
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .update_person_roles(&updates, now)
        .await?;
    for space in changed_spaces {
        write.record(
            WriteOperation::ChangeMember,
            tenant,
            vec![object_refs("person", person.id, Some(space))],
        );
    }
    assign_owners(write, tenant, &promotions, &change.roster, &change.people).await?;
    if !goal_spaces.is_empty() {
        super::pass_ineligible_goals(
            write,
            tenant,
            &goal_spaces,
            (person.id, None),
            ("role_changed", None),
        )
        .await?;
    }
    let departures = end_sponsored_work_in_spaces(write, tenant, person, &viewer_spaces).await?;
    write.record_member_departures(person.id, departures)?;
    pass_capped_requests(write, tenant, person.id, change, &lowered).await
}

async fn pass_capped_requests(
    write: &mut Write<'_>,
    tenant: &str,
    person: Uuid,
    change: &CapChange,
    lowered: &[Uuid],
) -> Result<(), SpaceRoleCapError> {
    if !lowered.is_empty() {
        pass_ineligible_requests(write, tenant, lowered, person, ("role_changed", None)).await?;
    }
    let archived: Vec<_> = change
        .spaces
        .iter()
        .filter(|space| {
            space.archived && space.lowered() && space.roles.authorized() == SpaceRole::Viewer
        })
        .map(|space| space.member.space_id)
        .collect();
    end_lost_keeping(write, tenant, &archived, person).await?;
    Ok(())
}
