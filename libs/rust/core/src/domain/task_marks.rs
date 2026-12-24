//! The tool mark and person of each agent a task answer names, read once for the whole answer.

use std::collections::{BTreeSet, HashMap};
use std::iter::once;

use sea_orm::DatabaseTransaction;
use uuid::Uuid;

use super::agent_names::AgentPerson;
use super::people::people_names;
use super::stored::require_stored_id;
use super::{
    Checkpoint, KnowledgeProposalVendor, Task, TaskLink, TaskRead, TaskResultVersion, TaskSummary,
    VerifiedActorKind, VerifiedItem, VerifiedOutcome,
};
use crate::repository::{MemberRepository, RESULT_BATCH};
use crate::{
    AgentFile, LatestResult, LibraryState, ResultDeliverable, TaskOutlineContent as Content,
    TaskOutlineHeader, TaskOutlineObject,
};

/// An agent's ID beside the mark it fills. Records box it: a debug build copies a task through many frames.
pub(super) type MarkSlot<'a> = (&'a str, &'a mut Option<Box<KnowledgeProposalVendor>>);
pub(super) type SponsorSlot<'a> = (&'a str, &'a mut Option<Box<AgentPerson>>);

pub(super) struct AgentDetailSlot<'a> {
    id: &'a str,
    mark: Option<&'a mut Option<Box<KnowledgeProposalVendor>>>,
    sponsor: &'a mut Option<Box<AgentPerson>>,
}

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
    let marks = fetch_vendor_marks(state, tx, tenant, &ids).await?;
    for ((_, mark), id) in slots.into_iter().zip(ids) {
        *mark = marks.get(&id).map(|found| Box::new(found.into()));
    }
    Ok(())
}

pub(super) async fn add_agent_sponsors(
    tx: &DatabaseTransaction,
    tenant: &str,
    slots: Vec<SponsorSlot<'_>>,
) -> anyhow::Result<()> {
    if slots.is_empty() {
        return Ok(());
    }
    let ids = slots
        .iter()
        .map(|(id, _)| require_stored_id(id))
        .collect::<Result<Vec<_>, _>>()?;
    let sponsors = fetch_agent_sponsors(tx, tenant, &ids).await?;
    for ((_, sponsor), id) in slots.into_iter().zip(ids) {
        *sponsor = sponsors.get(&id).cloned().map(Box::new);
    }
    Ok(())
}

pub(super) async fn add_agent_details(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    tenant: &str,
    slots: Vec<AgentDetailSlot<'_>>,
) -> anyhow::Result<()> {
    if slots.is_empty() {
        return Ok(());
    }
    let ids = slots
        .iter()
        .map(|slot| require_stored_id(slot.id))
        .collect::<Result<Vec<_>, _>>()?;
    let mark_ids: Vec<Uuid> = slots
        .iter()
        .zip(&ids)
        .filter_map(|(slot, id)| slot.mark.is_some().then_some(*id))
        .collect();
    let marks = if mark_ids.is_empty() {
        HashMap::new()
    } else {
        fetch_vendor_marks(state, tx, tenant, &mark_ids).await?
    };
    let sponsors = fetch_agent_sponsors(tx, tenant, &ids).await?;
    for (slot, id) in slots.into_iter().zip(ids) {
        if let Some(mark) = slot.mark {
            *mark = marks.get(&id).map(|found| Box::new(found.into()));
        }
        *slot.sponsor = sponsors.get(&id).cloned().map(Box::new);
    }
    Ok(())
}

async fn fetch_vendor_marks(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    tenant: &str,
    ids: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, crate::AgentVendorMark>> {
    let distinct: Vec<Uuid> = BTreeSet::from_iter(ids.iter().copied())
        .into_iter()
        .collect();
    let tenant = require_stored_id(tenant)?;
    let now = state.read_time();
    let mut marks = HashMap::new();
    for batch in distinct.chunks(RESULT_BATCH) {
        marks.extend(state.agent_vendor_marks(tx, tenant, batch, now).await?);
    }
    Ok(marks)
}

async fn fetch_agent_sponsors(
    tx: &DatabaseTransaction,
    tenant: &str,
    ids: &[Uuid],
) -> anyhow::Result<HashMap<Uuid, AgentPerson>> {
    let distinct: Vec<Uuid> = BTreeSet::from_iter(ids.iter().copied())
        .into_iter()
        .collect();
    let tenant_id = require_stored_id(tenant)?;
    let members = MemberRepository::builder().connection(tx).build();
    let mut accounts = HashMap::new();
    for batch in distinct.chunks(RESULT_BATCH) {
        for row in members.agents_by_ids(tenant_id, batch).await? {
            if let Some(agent_id) = row.agent_id {
                accounts.entry(agent_id).or_insert(row.account_id);
            }
        }
    }
    let person_ids: Vec<String> = BTreeSet::from_iter(accounts.values().copied())
        .into_iter()
        .map(|id| id.to_string())
        .collect();
    let names = if person_ids.is_empty() {
        HashMap::new()
    } else {
        people_names(tx, tenant, &person_ids).await?
    };
    Ok(accounts
        .into_iter()
        .filter_map(|(agent_id, account_id)| {
            let id = account_id.to_string();
            let name = names.get(&id)?.clone();
            Some((agent_id, AgentPerson { id, name }))
        })
        .collect())
}

pub(super) fn summary_slots<'a>(
    tasks: impl IntoIterator<Item = &'a mut TaskSummary>,
) -> Vec<AgentDetailSlot<'a>> {
    let named = |task: &'a mut TaskSummary| {
        let holder = named_slot(
            &task.agent_id,
            &task.agent_name,
            &mut task.agent_vendor,
            &mut task.agent_sponsor,
        );
        let planner = named_slot(
            &task.planner_agent_id,
            &task.planner_agent_name,
            &mut task.planner_agent_vendor,
            &mut task.planner_agent_sponsor,
        );
        holder.into_iter().chain(planner)
    };
    tasks.into_iter().flat_map(named).collect()
}

pub(super) fn checkpoint_slot(checkpoint: &mut Checkpoint) -> AgentDetailSlot<'_> {
    AgentDetailSlot {
        id: &checkpoint.agent.id,
        mark: Some(&mut checkpoint.agent_vendor),
        sponsor: &mut checkpoint.agent_sponsor,
    }
}

pub(super) fn result_slots(
    version: &mut TaskResultVersion,
) -> impl Iterator<Item = AgentDetailSlot<'_>> {
    let author = AgentDetailSlot {
        id: version.agent_id.as_str(),
        mark: Some(&mut version.agent_vendor),
        sponsor: &mut version.agent_sponsor,
    };
    once(author).chain(verified_slots(&mut version.result.verified))
}

/// The task, its links, files and checks, and the outline and results read with it.
pub(super) fn read_slots(read: &mut TaskRead) -> Vec<AgentDetailSlot<'_>> {
    let mut slots: Vec<_> = task_slots(&mut read.task).collect();
    slots.extend(read.files.iter_mut().map(file_sponsor_detail));
    let outline = read.outline.iter_mut().flat_map(|page| &mut page.items);
    slots.extend(outline.map(checkpoint_slot));
    let results = read.results.iter_mut().flat_map(|page| &mut page.items);
    slots.extend(results.flat_map(result_slots));
    slots
}

pub(super) fn verified_slots<'a>(
    items: impl IntoIterator<Item = &'a mut VerifiedItem>,
) -> impl Iterator<Item = AgentDetailSlot<'a>> {
    items
        .into_iter()
        .flat_map(|item| &mut item.outcomes)
        .filter_map(outcome_slot)
}

pub(super) fn file_slot(file: &mut AgentFile) -> AgentDetailSlot<'_> {
    AgentDetailSlot {
        id: &file.agent_id,
        mark: Some(&mut file.agent_vendor),
        sponsor: &mut file.agent_sponsor,
    }
}

pub(super) fn file_sponsor_slot(file: &mut AgentFile) -> SponsorSlot<'_> {
    (&file.agent_id, &mut file.agent_sponsor)
}

fn file_sponsor_detail(file: &mut AgentFile) -> AgentDetailSlot<'_> {
    AgentDetailSlot {
        id: &file.agent_id,
        mark: None,
        sponsor: &mut file.agent_sponsor,
    }
}

/// Each result's agent and the agents of its files.
pub(super) fn latest_slots(results: &mut [LatestResult]) -> Vec<AgentDetailSlot<'_>> {
    let mut slots = Vec::new();
    for result in results {
        slots.push(AgentDetailSlot {
            id: result.agent_id.as_str(),
            mark: Some(&mut result.agent_vendor),
            sponsor: &mut result.agent_sponsor,
        });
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
) -> Vec<AgentDetailSlot<'a>> {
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

fn outcome_slot(outcome: &mut VerifiedOutcome) -> Option<AgentDetailSlot<'_>> {
    let by = &mut outcome.by;
    (by.kind == VerifiedActorKind::Agent).then_some(AgentDetailSlot {
        id: &by.id,
        mark: Some(&mut by.vendor),
        sponsor: &mut by.sponsor,
    })
}

fn task_slots(task: &mut Task) -> impl Iterator<Item = AgentDetailSlot<'_>> {
    let agent = named_slot(
        &task.agent_id,
        &task.agent_name,
        &mut task.agent_vendor,
        &mut task.agent_sponsor,
    );
    let planner = named_slot(
        &task.planner_agent_id,
        &task.planner_agent_name,
        &mut task.planner_agent_vendor,
        &mut task.planner_agent_sponsor,
    );
    let changer = named_slot(
        &task.state_changed_agent_id,
        &task.state_changed_agent_name,
        &mut task.state_changed_agent_vendor,
        &mut task.state_changed_agent_sponsor,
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

fn link_slot(link: &mut TaskLink) -> Option<AgentDetailSlot<'_>> {
    named_slot(
        &link.agent_id,
        &link.agent_name,
        &mut link.agent_vendor,
        &mut link.agent_sponsor,
    )
}

/// Marks and sponsors are filled only where the answer gives the agent's name.
fn named_slot<'a>(
    id: &'a Option<String>,
    name: &Option<String>,
    mark: &'a mut Option<Box<KnowledgeProposalVendor>>,
    sponsor: &'a mut Option<Box<AgentPerson>>,
) -> Option<AgentDetailSlot<'a>> {
    id.as_deref()
        .filter(|_| name.is_some())
        .map(|id| AgentDetailSlot {
            id,
            mark: Some(mark),
            sponsor,
        })
}
