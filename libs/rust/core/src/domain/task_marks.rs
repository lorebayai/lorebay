//! The tool mark of each agent a task answer names, read once for the whole answer.

use std::collections::{BTreeSet, HashMap};
use std::iter::once;

use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::stored::require_stored_id;
use super::{
    Checkpoint, KnowledgeProposalVendor, Task, TaskLink, TaskRead, TaskResultVersion, TaskSummary,
    VerifiedActorKind, VerifiedItem, VerifiedOutcome,
};
use crate::repository::RESULT_BATCH;
use crate::{
    AgentFile, LatestResult, LibraryState, ResultDeliverable, TaskOutlineContent as Content,
    TaskOutlineHeader, TaskOutlineObject,
};

/// An agent's ID beside the mark it fills. Records box it: a debug build copies a task through many frames.
pub(super) type MarkSlot<'a> = (&'a str, &'a mut Option<Box<KnowledgeProposalVendor>>);

pub(super) async fn add_agent_marks(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    tenant: &str,
    slots: Vec<MarkSlot<'_>>,
) -> anyhow::Result<()> {
    let ids = slots
        .iter()
        .map(|(id, _)| require_stored_id(id))
        .collect::<Result<Vec<_>, _>>()?;
    let distinct: Vec<Uuid> = BTreeSet::from_iter(ids.iter().copied())
        .into_iter()
        .collect();
    let tenant = require_stored_id(tenant)?;
    let now = state.read_time();
    let mut marks = HashMap::new();
    for batch in distinct.chunks(RESULT_BATCH) {
        marks.extend(state.agent_vendor_marks(tx, tenant, batch, now).await?);
    }
    for ((_, mark), id) in slots.into_iter().zip(ids) {
        *mark = marks.get(&id).map(|found| Box::new(found.into()));
    }
    Ok(())
}

pub(super) fn summary_slots<'a>(
    tasks: impl IntoIterator<Item = &'a mut TaskSummary>,
) -> Vec<MarkSlot<'a>> {
    let named = |task: &'a mut TaskSummary| {
        let holder = named_slot(&task.agent_id, &task.agent_name, &mut task.agent_vendor);
        let planner = named_slot(
            &task.planner_agent_id,
            &task.planner_agent_name,
            &mut task.planner_agent_vendor,
        );
        holder.into_iter().chain(planner)
    };
    tasks.into_iter().flat_map(named).collect()
}

pub(super) fn checkpoint_slot(checkpoint: &mut Checkpoint) -> MarkSlot<'_> {
    (&checkpoint.agent.id, &mut checkpoint.agent_vendor)
}

pub(super) fn result_slots(version: &mut TaskResultVersion) -> impl Iterator<Item = MarkSlot<'_>> {
    let author = (version.agent_id.as_str(), &mut version.agent_vendor);
    once(author).chain(verified_slots(&mut version.result.verified))
}

/// The task, its links and checks, and the outline and results read with it.
pub(super) fn read_slots(read: &mut TaskRead) -> Vec<MarkSlot<'_>> {
    let mut slots: Vec<_> = task_slots(&mut read.task).collect();
    let outline = read.outline.iter_mut().flat_map(|page| &mut page.items);
    slots.extend(outline.map(checkpoint_slot));
    let results = read.results.iter_mut().flat_map(|page| &mut page.items);
    slots.extend(results.flat_map(result_slots));
    slots
}

pub(super) fn verified_slots<'a>(
    items: impl IntoIterator<Item = &'a mut VerifiedItem>,
) -> impl Iterator<Item = MarkSlot<'a>> {
    items
        .into_iter()
        .flat_map(|item| &mut item.outcomes)
        .filter_map(outcome_slot)
}

pub(super) fn file_slot(file: &mut AgentFile) -> MarkSlot<'_> {
    (&file.agent_id, &mut file.agent_vendor)
}

/// Each result's agent and the agents of its files.
pub(super) fn latest_slots(results: &mut [LatestResult]) -> Vec<MarkSlot<'_>> {
    let mut slots = Vec::new();
    for result in results {
        slots.push((result.agent_id.as_str(), &mut result.agent_vendor));
        for deliverable in &mut result.files {
            if let ResultDeliverable::File(file) = deliverable {
                slots.push(file_slot(&mut file.file));
            }
        }
    }
    slots
}

/// The records of one live outline page; its task summaries and requests are read with marks.
pub(super) fn outline_slots<'a>(
    header: Option<&'a mut TaskOutlineHeader>,
    objects: &'a mut [TaskOutlineObject],
) -> Vec<MarkSlot<'a>> {
    let mut slots = Vec::new();
    if let Some(header) = header {
        slots.extend(
            header
                .files
                .iter_mut()
                .map(|file| file_slot(&mut file.file)),
        );
        let checks = header
            .draft
            .iter_mut()
            .flat_map(|draft| &mut draft.verified);
        slots.extend(verified_slots(checks));
    }
    for object in objects {
        match &mut object.content {
            Content::Checkpoint(checkpoint) => slots.push(checkpoint_slot(checkpoint)),
            Content::File(file) | Content::LinkStatus(file) => {
                slots.push(file_slot(&mut file.file));
            }
            Content::Result(version) => slots.extend(result_slots(version)),
            Content::VerificationOutcome(_, _, outcome) => slots.extend(outcome_slot(outcome)),
            _ => {}
        }
    }
    slots
}

fn outcome_slot(outcome: &mut VerifiedOutcome) -> Option<MarkSlot<'_>> {
    let by = &mut outcome.by;
    (by.kind == VerifiedActorKind::Agent).then_some((&by.id, &mut by.vendor))
}

fn task_slots(task: &mut Task) -> impl Iterator<Item = MarkSlot<'_>> {
    let agent = named_slot(&task.agent_id, &task.agent_name, &mut task.agent_vendor);
    let planner = named_slot(
        &task.planner_agent_id,
        &task.planner_agent_name,
        &mut task.planner_agent_vendor,
    );
    let changer = named_slot(
        &task.state_changed_agent_id,
        &task.state_changed_agent_name,
        &mut task.state_changed_agent_vendor,
    );
    let checks = task
        .result
        .iter_mut()
        .flat_map(|result| &mut result.verified);
    let links = task
        .blocked_by
        .iter_mut()
        .chain(&mut task.blocks)
        .chain(&mut task.subtasks);
    [agent, planner, changer]
        .into_iter()
        .flatten()
        .chain(verified_slots(checks))
        .chain(links.filter_map(link_slot))
}

fn link_slot(link: &mut TaskLink) -> Option<MarkSlot<'_>> {
    named_slot(&link.agent_id, &link.agent_name, &mut link.agent_vendor)
}

/// A mark is filled only where the answer gives the agent's name.
fn named_slot<'a>(
    id: &'a Option<String>,
    name: &Option<String>,
    mark: &'a mut Option<Box<KnowledgeProposalVendor>>,
) -> Option<MarkSlot<'a>> {
    id.as_deref()
        .filter(|_| name.is_some())
        .map(|id| (id, mark))
}
