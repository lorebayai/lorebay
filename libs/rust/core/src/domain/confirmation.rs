use std::collections::{BTreeMap, BTreeSet};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use lorebay_messages::Message;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::stored::require_stored_id;
use super::{ArchivePreview, EraseKnowledgePreview, FileVersionDeletePreview, SpaceRoleCapPreview};
use crate::SpaceRole;
use crate::members::{AgentCounts, MemberFacts, PersonDeparturePreview};

/// Identifies the operation that produced a confirmation token.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConfirmationOperation {
    ArchiveSpace,
    ChangeSpaceRoleCap,
    DeleteFileVersion,
    DropGoal,
    EraseKnowledge,
    LeaveSpace,
    MakeAgentViewer,
    MakePersonViewer,
    RemoveMember,
    RemovePerson,
}

/// Identifies the target record that a confirmation token covers.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConfirmationTarget {
    AgentMember {
        space: Uuid,
        sponsor: Uuid,
        agent: Uuid,
    },
    FileVersion {
        file: Uuid,
        version: i64,
    },
    Goal(Uuid),
    KnowledgeEntry(Uuid),
    KnowledgeProposal(Uuid),
    KnowledgeVersion {
        entry: Uuid,
        version: i64,
    },
    OrgPerson {
        tenant: Uuid,
        person: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reader: Option<Uuid>,
    },
    Space(Uuid),
    SpaceMember {
        space: Uuid,
        person: Uuid,
    },
}

/// Counts and named items shown before archiving a space.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ArchiveFacts {
    pub(crate) agents_disconnected: u64,
    pub(crate) tasks_canceled: u64,
    pub(crate) planned_tasks_returned: u64,
    pub(crate) requests_withdrawn: u64,
    pub(crate) goals_frozen: u64,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) agents: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) goals: BTreeSet<Uuid>,
}

impl ArchiveFacts {
    pub(crate) fn capture(preview: &ArchivePreview) -> anyhow::Result<Self> {
        let agents = preview
            .agents
            .iter()
            .map(|agent| require_stored_id(&agent.id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let goals = preview
            .goals
            .iter()
            .map(|goal| require_stored_id(&goal.goal_id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        Ok(Self {
            agents_disconnected: preview.agents_disconnected,
            tasks_canceled: preview.tasks_canceled,
            planned_tasks_returned: preview.planned_tasks_returned,
            requests_withdrawn: preview.requests_withdrawn,
            goals_frozen: preview.goals_frozen,
            agents,
            goals,
        })
    }

    fn covers(&self, current: &Self) -> bool {
        current.agents_disconnected <= self.agents_disconnected
            && current.tasks_canceled <= self.tasks_canceled
            && current.planned_tasks_returned <= self.planned_tasks_returned
            && current.requests_withdrawn <= self.requests_withdrawn
            && current.goals_frozen <= self.goals_frozen
            && current.agents.is_subset(&self.agents)
            && current.goals.is_subset(&self.goals)
    }
}

/// Counts and flags shown before erasing Knowledge history, a version, or proposal text.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EraseKnowledgeFacts {
    pub(crate) erases_entry: bool,
    pub(crate) withdraws_reopened: bool,
    pub(crate) closes_reopened: bool,
    pub(crate) versions: u64,
    pub(crate) proposals: u64,
    pub(crate) comments: u64,
    pub(crate) pins: u64,
}

impl EraseKnowledgeFacts {
    pub(crate) fn capture(preview: &EraseKnowledgePreview) -> Self {
        Self {
            erases_entry: preview.erases_entry,
            withdraws_reopened: preview.withdraws_reopened,
            closes_reopened: preview.closes_reopened,
            versions: preview.versions,
            proposals: preview.proposals,
            comments: preview.comments,
            pins: preview.pins,
        }
    }

    fn covers(&self, current: &Self) -> bool {
        (!current.erases_entry || self.erases_entry)
            && (!current.withdraws_reopened || self.withdraws_reopened)
            && (!current.closes_reopened || self.closes_reopened)
            && current.versions <= self.versions
            && current.proposals <= self.proposals
            && current.comments <= self.comments
            && current.pins <= self.pins
    }
}

/// Citations shown before deleting a file version.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FileVersionDeleteFacts {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) checks: BTreeSet<(String, String)>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) results: BTreeSet<(String, i64)>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) pins: BTreeSet<Uuid>,
}

impl FileVersionDeleteFacts {
    pub(crate) fn capture(preview: &FileVersionDeletePreview) -> anyhow::Result<Self> {
        let mut checks = BTreeSet::new();
        for item in &preview.checks {
            let goal = item["goal"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing check goal key in delete preview"))?;
            let check = item["check"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing check key in delete preview"))?;
            checks.insert((goal.to_owned(), check.to_owned()));
        }
        let mut results = BTreeSet::new();
        for item in &preview.results {
            let task = item["task"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing result task key in delete preview"))?;
            let version = item["version"]
                .as_i64()
                .ok_or_else(|| anyhow::anyhow!("missing result version in delete preview"))?;
            results.insert((task.to_owned(), version));
        }
        let mut pins = BTreeSet::new();
        for item in &preview.pins {
            let id = item["id"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("missing pin id in delete preview"))?;
            pins.insert(require_stored_id(id)?);
        }
        Ok(Self {
            checks,
            results,
            pins,
        })
    }

    fn covers(&self, current: &Self) -> bool {
        current.checks.is_subset(&self.checks)
            && current.results.is_subset(&self.results)
            && current.pins.is_subset(&self.pins)
    }
}

/// Planned cancellations, released pursuer, and told tasks shown before dropping a goal.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DropGoalFacts {
    pub(crate) planned_canceled: u64,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) released_agents: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) told_tasks: BTreeSet<Uuid>,
}

impl DropGoalFacts {
    fn covers(&self, current: &Self) -> bool {
        current.planned_canceled <= self.planned_canceled
            && current.released_agents.is_subset(&self.released_agents)
            && current.told_tasks.is_subset(&self.told_tasks)
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrivateWorkFacts {
    pub(crate) tasks_canceled: u64,
    pub(crate) planned_tasks_returned: u64,
    pub(crate) requests_withdrawn: u64,
    pub(crate) goals_released: u64,
    pub(crate) spaces: u64,
}

impl PrivateWorkFacts {
    fn covers(&self, current: &Self) -> bool {
        current.tasks_canceled <= self.tasks_canceled
            && current.planned_tasks_returned <= self.planned_tasks_returned
            && current.requests_withdrawn <= self.requests_withdrawn
            && current.goals_released <= self.goals_released
            && current.spaces <= self.spaces
    }
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrivateRequestsFacts {
    pub(crate) count: u64,
    pub(crate) unassigned: u64,
    pub(crate) spaces: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrivateGoalsFacts {
    pub(crate) goals: u64,
    pub(crate) spaces: u64,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceOwnerFacts {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) owners: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) gaining_owner_ids: BTreeSet<Uuid>,
}

#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PrivateSpaceOwnersFacts {
    pub(crate) spaces: u64,
    pub(crate) yours: u64,
}

/// All visible and private facts shown before removing a person from an organization.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PersonRemovalFacts {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) agents: BTreeMap<Uuid, AgentCounts>,
    #[serde(default)]
    pub(crate) private_work: PrivateWorkFacts,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) withdrawn_requests: BTreeMap<String, u64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) passing_requests: BTreeMap<String, u64>,
    #[serde(default)]
    pub(crate) private_requests: PrivateRequestsFacts,
    #[serde(default)]
    pub(crate) outside_requests: u64,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) passing_goals: BTreeMap<Uuid, Uuid>,
    #[serde(default)]
    pub(crate) private_goals: PrivateGoalsFacts,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) space_owners: BTreeMap<Uuid, SpaceOwnerFacts>,
    #[serde(default)]
    pub(crate) private_space_owners: PrivateSpaceOwnersFacts,
    pub(crate) cli_sign_ins: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) server_lines: Vec<String>,
}

impl PersonRemovalFacts {
    pub(crate) fn capture(
        departure: &PersonDeparturePreview,
        cli_sign_ins: u64,
        server_lines: &[Message],
    ) -> anyhow::Result<Self> {
        let agents = AgentCounts::capture_map(&departure.agents)?;
        let private_work =
            departure
                .private_work
                .as_ref()
                .map_or_else(PrivateWorkFacts::default, |work| PrivateWorkFacts {
                    tasks_canceled: work.tasks_canceled,
                    planned_tasks_returned: work.planned_tasks_returned,
                    requests_withdrawn: work.requests_withdrawn,
                    goals_released: work.goals_released,
                    spaces: work.spaces,
                });
        let (withdrawn_requests, passing_requests, private_requests) = capture_requests(departure)?;
        let mut passing_goals = BTreeMap::new();
        for goal in &departure.passing_goals {
            passing_goals.insert(
                require_stored_id(&goal.goal_id)?,
                require_stored_id(&goal.recipient.id)?,
            );
        }
        let private_goals =
            departure
                .private_goals
                .as_ref()
                .map_or_else(PrivateGoalsFacts::default, |goals| PrivateGoalsFacts {
                    goals: goals.goals,
                    spaces: goals.spaces,
                });
        let (space_owners, private_space_owners) = capture_space_owners(departure)?;
        Ok(Self {
            agents,
            private_work,
            withdrawn_requests,
            passing_requests,
            private_requests,
            outside_requests: departure.outside_requests,
            passing_goals,
            private_goals,
            space_owners,
            private_space_owners,
            cli_sign_ins,
            server_lines: server_lines.iter().map(Message::english).collect(),
        })
    }

    fn covers(&self, current: &Self) -> bool {
        current.cli_sign_ins <= self.cli_sign_ins
            && current.server_lines == self.server_lines
            && self.private_work.covers(&current.private_work)
            && current.private_requests.count <= self.private_requests.count
            && current.private_requests.unassigned <= self.private_requests.unassigned
            && current.private_requests.spaces <= self.private_requests.spaces
            && current.outside_requests <= self.outside_requests
            && current.private_goals.goals <= self.private_goals.goals
            && current.private_goals.spaces <= self.private_goals.spaces
            && current.private_space_owners.spaces <= self.private_space_owners.spaces
            && current.private_space_owners.yours <= self.private_space_owners.yours
            && current
                .agents
                .iter()
                .all(|(agent, counts)| self.agents.get(agent).is_some_and(|s| s.covers(counts)))
            && covers_counts(&self.withdrawn_requests, &current.withdrawn_requests)
            && covers_counts(&self.passing_requests, &current.passing_requests)
            && current
                .passing_goals
                .iter()
                .all(|(goal, recipient)| self.passing_goals.get(goal) == Some(recipient))
            && current.space_owners.iter().all(|(space, cur)| {
                self.space_owners.get(space).is_some_and(|shown| {
                    cur.owners.is_subset(&shown.owners)
                        && cur.gaining_owner_ids.is_subset(&shown.gaining_owner_ids)
                })
            })
    }
}

type RequestFacts = (
    BTreeMap<String, u64>,
    BTreeMap<String, u64>,
    PrivateRequestsFacts,
);

fn capture_requests(departure: &PersonDeparturePreview) -> anyhow::Result<RequestFacts> {
    let mut withdrawn_requests = BTreeMap::new();
    for group in &departure.withdrawn_requests {
        let key = group
            .space_id
            .as_deref()
            .map(require_stored_id)
            .transpose()?
            .map_or_else(|| "outside".to_owned(), |id| id.to_string());
        *withdrawn_requests.entry(key).or_default() += group.count;
    }
    let mut passing_requests = BTreeMap::new();
    for group in &departure.passing_requests {
        let space_id = require_stored_id(&group.space_id)?;
        let recipient = group
            .recipient
            .as_ref()
            .map(|person| require_stored_id(&person.id))
            .transpose()?
            .map_or_else(|| "unassigned".to_owned(), |id| id.to_string());
        *passing_requests
            .entry(format!("{space_id}:{recipient}"))
            .or_default() += group.count;
    }
    let private_requests = departure.private_requests.as_ref().map_or_else(
        PrivateRequestsFacts::default,
        |requests| PrivateRequestsFacts {
            count: requests.count,
            unassigned: requests.unassigned,
            spaces: requests.spaces,
        },
    );
    Ok((withdrawn_requests, passing_requests, private_requests))
}

fn capture_space_owners(
    departure: &PersonDeparturePreview,
) -> anyhow::Result<(BTreeMap<Uuid, SpaceOwnerFacts>, PrivateSpaceOwnersFacts)> {
    let mut space_owners = BTreeMap::new();
    for space in &departure.space_owners {
        let owners = space
            .owners
            .iter()
            .map(|person| require_stored_id(&person.id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let gaining_owner_ids = space
            .gaining_owner_ids
            .iter()
            .map(|id| require_stored_id(id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        space_owners.insert(
            require_stored_id(&space.space_id)?,
            SpaceOwnerFacts {
                owners,
                gaining_owner_ids,
            },
        );
    }
    let private_space_owners = departure.private_space_owners.as_ref().map_or_else(
        PrivateSpaceOwnersFacts::default,
        |owners| PrivateSpaceOwnersFacts {
            spaces: owners.spaces,
            yours: owners.yours,
        },
    );
    Ok((space_owners, private_space_owners))
}

fn covers_counts(shown: &BTreeMap<String, u64>, current: &BTreeMap<String, u64>) -> bool {
    current
        .iter()
        .filter(|(_, count)| **count > 0)
        .all(|(key, count)| shown.get(key).is_some_and(|s| count <= s))
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CappedSpaceFacts {
    pub(crate) from: SpaceRole,
    pub(crate) to: SpaceRole,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) new_owners: BTreeSet<Uuid>,
    #[serde(default)]
    pub(crate) member: MemberFacts,
}

/// Per-space role cap facts and exact Host lines.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceRoleCapFacts {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) spaces: BTreeMap<Uuid, CappedSpaceFacts>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) server_lines: Vec<String>,
}

impl SpaceRoleCapFacts {
    pub(crate) fn capture(preview: &SpaceRoleCapPreview) -> anyhow::Result<Self> {
        let mut spaces = BTreeMap::new();
        for space in &preview.spaces {
            let space_id = require_stored_id(&space.space_id)?;
            let new_owners = space
                .new_owners
                .iter()
                .map(|person| require_stored_id(&person.id))
                .collect::<Result<BTreeSet<_>, _>>()?;
            let member = MemberFacts::capture_parts(
                &space.goals,
                &space.requests,
                space.requests_withdrawn,
                &space.agents,
            )?;
            spaces.insert(
                space_id,
                CappedSpaceFacts {
                    from: space.from,
                    to: space.to,
                    new_owners,
                    member,
                },
            );
        }
        Ok(Self {
            spaces,
            server_lines: preview.lines.iter().map(Message::english).collect(),
        })
    }

    fn covers(&self, current: &Self) -> bool {
        current.server_lines == self.server_lines
            && current.spaces.iter().all(|(space, cur)| {
                self.spaces.get(space).is_some_and(|shown| {
                    cur.from == shown.from
                        && cur.to == shown.to
                        && cur.new_owners.is_subset(&shown.new_owners)
                        && shown.member.covers(&cur.member)
                })
            })
    }
}

/// Operation-specific preview facts carried by a confirmation value.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConfirmationFacts {
    Archive(ArchiveFacts),
    DropGoal(DropGoalFacts),
    EraseKnowledge(EraseKnowledgeFacts),
    FileVersionDelete(FileVersionDeleteFacts),
    Member(MemberFacts),
    PersonRemoval(PersonRemovalFacts),
    SpaceRoleCap(SpaceRoleCapFacts),
}

impl ConfirmationFacts {
    fn covers(&self, current: &Self) -> bool {
        match (self, current) {
            (Self::Archive(shown), Self::Archive(actual)) => shown.covers(actual),
            (Self::DropGoal(shown), Self::DropGoal(actual)) => shown.covers(actual),
            (Self::EraseKnowledge(shown), Self::EraseKnowledge(actual)) => shown.covers(actual),
            (Self::FileVersionDelete(shown), Self::FileVersionDelete(actual)) => {
                shown.covers(actual)
            }
            (Self::Member(shown), Self::Member(actual)) => shown.covers(actual),
            (Self::PersonRemoval(shown), Self::PersonRemoval(actual)) => shown.covers(actual),
            (Self::SpaceRoleCap(shown), Self::SpaceRoleCap(actual)) => shown.covers(actual),
            _ => false,
        }
    }
}

/// Opaque confirmation value binding a destructive confirmation to what its preview showed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Confirmation {
    pub(crate) operation: ConfirmationOperation,
    pub(crate) target: ConfirmationTarget,
    pub(crate) facts: ConfirmationFacts,
}

impl Confirmation {
    pub(crate) fn encode(&self) -> anyhow::Result<String> {
        let json = serde_json::to_vec(self)?;
        Ok(URL_SAFE_NO_PAD.encode(json))
    }

    pub(crate) fn decode(token: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(token).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    pub(crate) fn verify(submitted: &str, current: &Self) -> bool {
        Self::decode(submitted).is_some_and(|shown| {
            shown.operation == current.operation
                && shown.target == current.target
                && shown.facts.covers(&current.facts)
        })
    }
}

/// Opaque confirmation wrapper for organization person removals handled by `lorebay-auth`.
#[derive(Clone, Debug)]
pub struct PersonRemovalConfirmation(Confirmation);

impl PersonRemovalConfirmation {
    /// Captures the shown facts of an org removal preview for `reader`.
    pub fn capture(
        (tenant, person, reader): (Uuid, Uuid, Uuid),
        departure: &PersonDeparturePreview,
        cli_sign_ins: u64,
        server_lines: &[Message],
    ) -> anyhow::Result<Self> {
        let facts = PersonRemovalFacts::capture(departure, cli_sign_ins, server_lines)?;
        Ok(Self(Confirmation {
            operation: ConfirmationOperation::RemovePerson,
            target: ConfirmationTarget::OrgPerson {
                tenant,
                person,
                reader: Some(reader),
            },
            facts: ConfirmationFacts::PersonRemoval(facts),
        }))
    }

    /// Encodes this confirmation into its opaque wire token.
    pub fn encode(&self) -> anyhow::Result<String> {
        self.0.encode()
    }

    /// Verifies that `submitted` matches this target and covers all current facts.
    pub fn verify(&self, submitted: &str) -> bool {
        Confirmation::verify(submitted, &self.0)
    }
}
