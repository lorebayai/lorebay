use std::collections::{HashMap, HashSet};

use sea_orm::{ConnectionTrait, DbErr};
use uuid::Uuid;

use super::task_review::TaskReviewState;
use crate::entity::{space_agent_file, space_task_result};
use crate::repository::{TaskRepository, TaskResultDeliverableRepository};
use crate::{AgentFile, FileVersion, FileVersionState};

/// The files whose work was declined or canceled, and their versions an accepted result keeps.
pub(super) struct TurnedDown {
    accepted: HashSet<(Uuid, Option<u64>)>,
    files: HashMap<Uuid, FileVersionState>,
}

impl TurnedDown {
    pub(super) async fn load(
        tx: &impl ConnectionTrait,
        files: &[space_agent_file::Model],
    ) -> Result<Self, DbErr> {
        let mut turned_down = Self::of_tasks(tx, files).await?;
        if turned_down.files.is_empty() {
            return Ok(turned_down);
        }
        let ids: Vec<_> = turned_down.files.keys().copied().collect();
        let rows = TaskResultDeliverableRepository::builder()
            .connection(tx)
            .build()
            .verdicts_of_files(&ids)
            .await?;
        // Oldest result first, so the latest result that holds a version has the last word.
        let verdicts: HashMap<_, _> = rows
            .into_iter()
            .map(|(file, number, verdict)| ((file, number.map(|number| number as u64)), verdict))
            .collect();
        turned_down.accepted = verdicts
            .into_iter()
            .filter(|(_, verdict)| verdict == TaskReviewState::Accepted.as_str())
            .map(|(version, _)| version)
            .collect();
        Ok(turned_down)
    }

    /// Without the accepted versions, for a finished result, whose own verdict says it.
    pub(super) async fn of_tasks(
        tx: &impl ConnectionTrait,
        files: &[space_agent_file::Model],
    ) -> Result<Self, DbErr> {
        let tasks: Vec<_> = files
            .iter()
            .map(|file| file.task_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let tasks: HashMap<_, _> = TaskRepository::builder()
            .connection(tx)
            .build()
            .turned_down(&tasks)
            .await?
            .into_iter()
            .map(|(task, verdict)| {
                let declined = verdict.as_deref() == Some(TaskReviewState::Declined.as_str());
                let state = if declined {
                    FileVersionState::Declined
                } else {
                    FileVersionState::Canceled
                };
                (task, state)
            })
            .collect();
        let files = files
            .iter()
            .filter_map(|file| Some((file.id, *tasks.get(&file.task_id)?)))
            .collect();
        Ok(Self {
            accepted: HashSet::new(),
            files,
        })
    }

    /// Sets the state a stored version or a link answers with.
    pub(super) fn mark(&self, file: Uuid, answer: &mut AgentFile) {
        answer.state = self.state(file, answer.version, answer.state);
    }

    /// Sets the state one version in a file's history answers with.
    pub(super) fn mark_version(&self, file: Uuid, version: &mut FileVersion) {
        if let FileVersion::Live { number, state, .. } = version
            && let Some(answered) = self.state(file, Some(*number), Some(*state))
        {
            *state = answered;
        }
    }

    /// Sets the state a finished result's file answers with, from that result's own verdict.
    pub(super) fn mark_in(
        &self,
        result: &space_task_result::Model,
        file: Uuid,
        answer: &mut AgentFile,
    ) {
        let accepted = result.review_state == TaskReviewState::Accepted.as_str();
        answer.state = self.state_in(file, answer.state, accepted);
    }

    pub(super) fn state(
        &self,
        file: Uuid,
        version: Option<u64>,
        stored: Option<FileVersionState>,
    ) -> Option<FileVersionState> {
        self.state_in(file, stored, self.accepted.contains(&(file, version)))
    }

    /// The one rule: unless an accepted result keeps it, a version that isn't superseded says
    /// that its work was turned down.
    fn state_in(
        &self,
        file: Uuid,
        stored: Option<FileVersionState>,
        accepted: bool,
    ) -> Option<FileVersionState> {
        match self.files.get(&file) {
            Some(&turned_down) if !accepted && stored != Some(FileVersionState::Superseded) => {
                Some(turned_down)
            }
            _ => stored,
        }
    }
}
