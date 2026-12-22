use std::collections::{BTreeSet, HashMap, HashSet};

use uuid::Uuid;

use super::{
    ChapterRecords, Content, OutlineOrder, OutlineRead, Target, TaskError, TaskOutlineHeader,
};
use crate::domain::agent_file_stores::{file_scopes, version_scopes};
use crate::domain::agent_files::link_person_names;
use crate::domain::agent_names::agent_names;
use crate::domain::space_files::{FileVisibility, file_summary};
use crate::domain::stored::{require_stored_id, wire_time};
use crate::domain::task_results::build_result_versions;
use crate::domain::task_verdicts::format_verdict_words;
use crate::domain::task_verified::derive_state;
use crate::entity::{space_agent_file as file, space_agent_file_version as version};
use crate::repository::{AgentFileRepository, RESULT_BATCH, ResultSectionTimes, TaskRepository};
use crate::{
    ResultDeliverable, SpaceFileSummary, TaskResult, TaskResultVersion, TaskVerdict, decode_task_id,
};

impl OutlineRead<'_> {
    pub(super) async fn work_records(
        &self,
        records: &mut ChapterRecords<'_>,
        header: &mut TaskOutlineHeader,
    ) -> Result<(), TaskError> {
        let tx = self.handle.transaction();
        let (mut files, mut versions) = if self.space_allows("get_file").await? {
            let repo = AgentFileRepository::builder().connection(tx).build();
            let versions = self.repo().versions().await?;
            let mut files = repo
                .completed_for_task(self.task.space_id, self.task.id)
                .await?;
            let mut known = files.iter().map(|file| file.id).collect::<HashSet<_>>();
            // Erasing the latest version clears the parent completion time.
            let parents = versions
                .iter()
                .filter_map(|row| known.insert(row.file_id).then_some(row.file_id))
                .collect::<Vec<_>>();
            files.extend(repo.by_ids(&parents).await?);
            (files, versions)
        } else {
            (Vec::new(), Vec::new())
        };
        let allowed = self
            .policy_allowed(files.iter().map(|file| Target::File(file.id)).collect())
            .await?;
        if !allowed.is_empty() {
            files.retain(|file| allowed.contains(&Target::File(file.id)));
            versions.retain(|row| allowed.contains(&Target::File(row.file_id)));
            self.file_records(records, header, files, versions).await?;
        }

        self.result_records(records, header, &allowed).await
    }

    async fn result_records(
        &self,
        records: &mut ChapterRecords<'_>,
        header: &mut TaskOutlineHeader,
        allowed: &BTreeSet<Target>,
    ) -> Result<(), TaskError> {
        let rows = self.repo().results(self.chapter.is_none()).await?;
        if rows.is_empty() {
            return Ok(());
        }
        let mut times = if rows.iter().any(|row| row.version > 0) {
            self.repo().result_section_times().await?
        } else {
            ResultSectionTimes::default()
        };
        let result_ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
        let results =
            build_result_versions(self.handle, &self.caller.tenant_id, self.task, rows).await?;
        let duplicates = self.visible_duplicates(&results).await?;
        for (result_id, mut version) in result_ids.into_iter().zip(results) {
            redact_evidence(&mut version.result, allowed);
            version.result = version.result.with_empty_sections();
            if version.version == 0 {
                header.draft = Some(version.result);
                continue;
            }

            for verdict in version.verdicts.drain(..) {
                add_verdict(records, verdict, &duplicates)?;
            }
            add_result_sections(records, &mut times, result_id, &mut version)?;
            records.push(
                OutlineOrder::Result,
                version.created_at,
                result_id,
                Content::Result(Box::new(version)),
            );
        }
        Ok(())
    }

    async fn file_records(
        &self,
        records: &mut ChapterRecords<'_>,
        header: &mut TaskOutlineHeader,
        files: Vec<file::Model>,
        versions: Vec<version::Model>,
    ) -> Result<(), TaskError> {
        let tx = self.handle.transaction();
        let covered = FileVisibility::load_covered(
            tx,
            files
                .iter()
                .flat_map(|file| file_scopes(file.tenant_id, file))
                .chain(versions.iter().flat_map(version_scopes))
                .collect::<HashSet<_>>(),
        )
        .await?;
        let mut by_file = HashMap::<_, Vec<_>>::new();
        for row in &versions {
            by_file.entry(row.file_id).or_default().push(row);
        }
        let agents = agent_names(tx, &[self.task.space_id]).await?;
        let people = link_person_names(tx, &self.caller.tenant_id, &files).await?;
        for file in files {
            if file.link_address.is_some()
                && FileVisibility::tombstone_at(&file, None, &covered).is_none()
            {
                let (id, at) = (file.id, wire_time(file.created_at));
                let summary = file_summary(file, None, self.task.number, &agents, &people)
                    .map_err(anyhow::Error::from)?;
                add_link(records, header, id, at, summary);
                continue;
            }
            for version in by_file.remove(&file.id).into_iter().flatten() {
                let Some(at) = version.completed_at.map(wire_time) else {
                    continue;
                };
                let on_shelf =
                    self.chapter.is_none() && file.latest_version == version.version_number;
                if (!on_shelf && !records.contains(at))
                    || FileVisibility::tombstone_at(&file, Some(version), &covered).is_some()
                {
                    continue;
                }
                let mut summary = file_summary(
                    file.clone(),
                    Some(version),
                    self.task.number,
                    &agents,
                    &people,
                )
                .map_err(anyhow::Error::from)?;
                summary.file.text = None;
                if on_shelf {
                    header.files.push(summary.clone());
                }
                records.push(
                    OutlineOrder::File,
                    at,
                    version.id,
                    Content::File(Box::new(summary)),
                );
            }
        }
        Ok(())
    }

    async fn visible_duplicates(
        &self,
        results: &[TaskResultVersion],
    ) -> Result<HashSet<Uuid>, TaskError> {
        let ids = results
            .iter()
            .flat_map(|result| &result.verdicts)
            .filter_map(|verdict| verdict.decline_of.as_ref())
            .filter_map(|target| decode_task_id(target.task_id.expose()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>();
        let mut targets = Vec::new();
        let repo = TaskRepository::builder()
            .connection(self.handle.transaction())
            .build();
        let space = self.task.space_id.to_string();
        for batch in ids.chunks(RESULT_BATCH) {
            targets.extend(
                repo.by_random_ids(&space, batch)
                    .await?
                    .into_iter()
                    .map(|task| Target::Task(task.id, task.random_id)),
            );
        }
        Ok(self
            .visible(targets)
            .await?
            .into_iter()
            .filter_map(|target| match target {
                Target::Task(_, public) => Some(public),
                _ => None,
            })
            .collect())
    }
}

fn add_link(
    records: &mut ChapterRecords<'_>,
    header: &mut TaskOutlineHeader,
    id: Uuid,
    at: i64,
    mut summary: SpaceFileSummary,
) {
    if records.selected.is_none() {
        header.files.push(summary.clone());
    }
    let status_at = summary
        .file
        .link
        .as_ref()
        .filter(|link| link.status.is_some())
        .and_then(|link| link.status_at);
    if let Some(status_at) = status_at {
        records.push(
            OutlineOrder::LinkStatus,
            status_at,
            id,
            Content::LinkStatus(Box::new(summary.clone())),
        );
        if let Some(link) = &mut summary.file.link {
            link.status = None;
            link.status_at = None;
        }
    }
    records.push(OutlineOrder::File, at, id, Content::File(Box::new(summary)));
}

fn add_verdict(
    records: &mut ChapterRecords<'_>,
    mut verdict: TaskVerdict,
    duplicates: &HashSet<Uuid>,
) -> Result<(), TaskError> {
    if verdict.decline_of.as_ref().is_some_and(|target| {
        !decode_task_id(target.task_id.expose()).is_some_and(|id| duplicates.contains(&id))
    }) {
        verdict.decline_of = None;
        verdict.words = format_verdict_words(
            verdict.verdict,
            verdict.version,
            &verdict.by.name,
            verdict.own_party,
            (verdict.decline_reason, None),
        );
    }
    records.push(
        OutlineOrder::Verdict,
        verdict.at,
        require_stored_id(&verdict.id)?,
        Content::Verdict(Box::new(verdict)),
    );
    Ok(())
}

fn add_result_sections(
    records: &mut ChapterRecords<'_>,
    times: &mut ResultSectionTimes,
    result_id: Uuid,
    version: &mut TaskResultVersion,
) -> Result<(), TaskError> {
    let result = &mut version.result;
    let number = version.version;
    for ((id, at), decision) in times
        .decisions
        .remove(&result_id)
        .into_iter()
        .flatten()
        .zip(result.decisions.drain(..))
    {
        records.push(
            OutlineOrder::Decision,
            wire_time(at),
            id,
            Content::Decision(number, Box::new(decision)),
        );
    }
    for ((id, at), note) in times
        .notes
        .remove(&result_id)
        .into_iter()
        .flatten()
        .zip(result.open.drain(..))
    {
        records.push(
            OutlineOrder::OpenNote,
            wire_time(at),
            id,
            Content::OpenNote(number, Box::new(note)),
        );
    }
    for ((id, at), mut check) in times
        .checks
        .remove(&result_id)
        .into_iter()
        .flatten()
        .zip(result.verified.drain(..))
    {
        for outcome in check.outcomes.drain(..) {
            records.push(
                OutlineOrder::VerificationOutcome,
                outcome.at,
                require_stored_id(&outcome.id)?,
                Content::VerificationOutcome(number, check.key.clone(), Box::new(outcome)),
            );
        }
        (check.state, check.state_line) = derive_state(check.outcome, &version.agent_name, &[]);
        records.push(
            OutlineOrder::Verification,
            wire_time(at),
            id,
            Content::Verification(number, Box::new(check)),
        );
    }
    result.verified_count = None;
    Ok(())
}

fn redact_evidence(result: &mut TaskResult, allowed: &BTreeSet<Target>) {
    let mut visible_versions = HashSet::new();
    result.deliverables.retain_mut(|entry| {
        let ResultDeliverable::File(file) = entry else {
            return false;
        };
        if !require_stored_id(&file.file.id).is_ok_and(|id| allowed.contains(&Target::File(id))) {
            return false;
        }
        file.file.text = None;
        visible_versions.insert((file.file.id.clone(), file.file.version));
        true
    });
    for note in &mut result.open {
        note.passage = note.passage.take().filter(|passage| {
            visible_versions.contains(&(passage.file.id.clone(), Some(passage.version)))
        });
    }
}
