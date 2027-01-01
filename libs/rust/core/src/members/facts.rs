use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::MemberRemovalPreview;
use crate::PersonRequestError;
use crate::domain::stored::require_stored_id;

/// Destructive effect counts and named work captured per sponsored agent, keyed by agent ID.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentCounts {
    pub(crate) goals_released: u64,
    pub(crate) tasks_canceled: u64,
    pub(crate) planned_tasks_returned: u64,
    pub(crate) requests_withdrawn: u64,
    #[builder(default = BTreeSet::new())]
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) canceled_tasks: BTreeSet<Uuid>,
    #[builder(default = BTreeSet::new())]
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) returned_tasks: BTreeSet<Uuid>,
    #[builder(default = BTreeSet::new())]
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) withdrawn_requests: BTreeSet<Uuid>,
}

impl AgentCounts {
    /// Captures a map of agent ID to destructive effect counts from removal previews.
    pub(crate) fn capture_map(
        previews: &[super::AgentRemovalPreview],
    ) -> Result<BTreeMap<Uuid, Self>, PersonRequestError> {
        let mut agents = BTreeMap::new();
        for agent in previews {
            let canceled_tasks = agent
                .canceled_tasks
                .iter()
                .map(|item| require_stored_id(&item.id))
                .collect::<Result<BTreeSet<_>, _>>()?;
            let returned_tasks = agent
                .returned_tasks
                .iter()
                .map(|item| require_stored_id(&item.id))
                .collect::<Result<BTreeSet<_>, _>>()?;
            let withdrawn_requests = agent
                .withdrawn_requests
                .iter()
                .map(|item| require_stored_id(&item.id))
                .collect::<Result<BTreeSet<_>, _>>()?;
            agents.insert(
                require_stored_id(&agent.agent_id)?,
                Self {
                    goals_released: agent.goals_released,
                    tasks_canceled: agent.tasks_canceled,
                    planned_tasks_returned: agent.planned_tasks_returned,
                    requests_withdrawn: agent.requests_withdrawn,
                    canceled_tasks,
                    returned_tasks,
                    withdrawn_requests,
                },
            );
        }
        Ok(agents)
    }

    /// Returns true when every current count stays at or below the shown count and named work is a subset.
    pub(crate) fn covers(&self, current: &Self) -> bool {
        current.goals_released <= self.goals_released
            && current.tasks_canceled <= self.tasks_canceled
            && current.planned_tasks_returned <= self.planned_tasks_returned
            && current.requests_withdrawn <= self.requests_withdrawn
            && current.canceled_tasks.is_subset(&self.canceled_tasks)
            && current.returned_tasks.is_subset(&self.returned_tasks)
            && current
                .withdrawn_requests
                .is_subset(&self.withdrawn_requests)
    }
}

/// Goal destinations, open-request counts and agent effects shown for a member preview.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct MemberFacts {
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) goals: BTreeMap<Uuid, Uuid>,
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) requests: BTreeMap<Uuid, u64>,
    #[builder(default = 0)]
    #[serde(default, skip_serializing_if = "is_zero")]
    pub(crate) requests_withdrawn: u64,
    #[builder(default = BTreeMap::new())]
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) agents: BTreeMap<Uuid, AgentCounts>,
}

impl MemberFacts {
    /// Captures the comparable facts from a member-family preview.
    pub(crate) fn capture(preview: &MemberRemovalPreview) -> Result<Self, PersonRequestError> {
        Self::capture_parts(
            &preview.goals,
            &preview.requests,
            preview.requests_withdrawn,
            &preview.agents,
        )
    }

    /// Captures comparable member-family facts from their preview components.
    pub(crate) fn capture_parts(
        goal_previews: &[super::PassingGoalPreview],
        request_previews: &[super::PassingRequestsPreview],
        requests_withdrawn: u64,
        agent_previews: &[super::AgentRemovalPreview],
    ) -> Result<Self, PersonRequestError> {
        let mut goals = BTreeMap::new();
        for goal in goal_previews {
            goals.insert(
                require_stored_id(&goal.goal_id)?,
                require_stored_id(&goal.recipient.id)?,
            );
        }
        let mut requests = BTreeMap::new();
        for group in request_previews {
            *requests
                .entry(require_stored_id(&group.recipient.id)?)
                .or_default() += group.count;
        }
        let agents = AgentCounts::capture_map(agent_previews)?;
        Ok(Self {
            goals,
            requests,
            requests_withdrawn,
            agents,
        })
    }

    /// Returns true when `current` introduces no new named items or higher counts.
    pub(crate) fn covers(&self, current: &Self) -> bool {
        current.requests_withdrawn <= self.requests_withdrawn
            && current
                .goals
                .iter()
                .all(|(goal, recipient)| self.goals.get(goal) == Some(recipient))
            && current
                .requests
                .iter()
                .filter(|(_, count)| **count > 0)
                .all(|(recipient, count)| {
                    self.requests
                        .get(recipient)
                        .is_some_and(|shown| count <= shown)
                })
            && current
                .agents
                .iter()
                .all(|(agent, counts)| self.agents.get(agent).is_some_and(|s| s.covers(counts)))
    }
}

fn is_zero(count: &u64) -> bool {
    *count == 0
}
