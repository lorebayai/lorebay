use std::collections::BTreeSet;

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::stored::require_stored_id;
use super::{ArchivePreview, FileVersionDeletePreview};
use crate::members::MemberFacts;

/// Identifies the operation that produced a confirmation token.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConfirmationOperation {
    ArchiveSpace,
    DeleteFile,
    LeaveSpace,
    MakeAgentViewer,
    MakePersonViewer,
    RemoveMember,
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

/// Affected checks, results, and pins shown before deleting a file version.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteFileFacts {
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) checks: BTreeSet<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) results: BTreeSet<(String, i64)>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub(crate) pins: BTreeSet<Uuid>,
}

impl DeleteFileFacts {
    pub(crate) fn capture(preview: &FileVersionDeletePreview) -> anyhow::Result<Self> {
        let checks = parse_uuid_field(&preview.checks, "id")?;
        let pins = parse_uuid_field(&preview.pins, "id")?;
        let mut results = BTreeSet::new();
        for item in &preview.results {
            let task_id = item["task_id"]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("Preview result missing task_id"))?;
            let version = item["version"]
                .as_i64()
                .ok_or_else(|| anyhow::anyhow!("Preview result missing version"))?;
            results.insert((task_id.to_owned(), version));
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

fn parse_uuid_field(items: &[serde_json::Value], key: &str) -> anyhow::Result<BTreeSet<Uuid>> {
    items
        .iter()
        .map(|item| {
            let raw = item[key]
                .as_str()
                .ok_or_else(|| anyhow::anyhow!("Preview item missing {key}"))?;
            Uuid::parse_str(raw).map_err(anyhow::Error::from)
        })
        .collect()
}

/// Operation-specific preview facts carried by a confirmation value.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConfirmationFacts {
    Archive(ArchiveFacts),
    DeleteFile(DeleteFileFacts),
    Member(MemberFacts),
}

impl ConfirmationFacts {
    fn covers(&self, current: &Self) -> bool {
        match (self, current) {
            (Self::Archive(shown), Self::Archive(actual)) => shown.covers(actual),
            (Self::DeleteFile(shown), Self::DeleteFile(actual)) => shown.covers(actual),
            (Self::Member(shown), Self::Member(actual)) => shown.covers(actual),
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
