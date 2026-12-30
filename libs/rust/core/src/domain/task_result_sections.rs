use chrono::{DateTime, FixedOffset};
use lorebay_messages::message;
use lorebay_storage::{Scope, ScopeKind};
use std::collections::{BTreeSet, HashMap};
use std::slice::from_ref;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, Set};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_reports::LinkReports;
use super::agent_file_stores::file_scopes;
use super::agent_files::{file_display_name, file_person_names};
use super::agent_names::{agent_names_for_reader, former_person_name};
use super::export_build::load_export_people;
use super::file_gone::{FILE_GONE_DELETED, FILE_GONE_ERASED, erased_values, gone_line};
use super::id::primary_key;
use super::key::{KeyKind, format_key, parse_key};
use super::people::people_with_former;
use super::space_files::{FileVisibility, SpaceFileSummary, file_summary};
use super::task_input::validate_one_line_form;
use super::task_passages::ResolvedPassage;
use super::task_verified::{VerifiedItem, VerifiedItemInput, prepare_verified_items};
use super::turned_down::TurnedDown;
use super::{TaskError, TaskTextError, reject_nul};
use crate::entity::{
    space_agent_file, space_agent_file_version, space_task, space_task_result,
    space_task_result_decision, space_task_result_deliverable, space_task_result_open_note,
    space_task_verified_item,
};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, TaskResultDecisionRepository,
    TaskResultDeliverableRepository, TaskResultOpenNoteRepository,
};
use crate::search_text::folded_text;
use crate::{AgentFileError, Caller, TextSanitizer, messages};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfidenceLevel {
    High,
    Low,
    Medium,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenNoteKind {
    #[default]
    Note,
    WatchFor,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "Result sections follow the contract order."
)]
pub enum ResultSection {
    Headline,
    Deliverables,
    Decisions,
    Verified,
    Open,
    Next,
    Confidence,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecisionInput {
    pub choice: String,
    #[builder(default = None)]
    pub reason: Option<String>,
    #[builder(default = None)]
    pub alternatives_ruled_out: Option<String>,
    #[builder(default = None)]
    pub dead_ends: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecisionItem {
    pub choice: String,
    pub reason: Option<String>,
    pub alternatives_ruled_out: Option<String>,
    pub dead_ends: Option<String>,
    pub checkpoint: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotePassageInput {
    pub file: String,
    #[builder(default = None)]
    pub version: Option<i64>,
    #[builder(default = None)]
    pub start: Option<i64>,
    #[builder(default = None)]
    pub end: Option<i64>,
    pub quote: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct NotePassage {
    pub file: PassageFile,
    pub version: u64,
    pub lines: PassageLines,
    pub quote: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PassageFile {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct PassageLines {
    pub start: u64,
    pub end: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OpenNoteInput {
    #[builder(default = OpenNoteKind::Note)]
    pub kind: OpenNoteKind,
    pub text: String,
    #[builder(default = None)]
    pub if_happens: Option<String>,
    #[builder(default = None)]
    pub passage: Option<NotePassageInput>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OpenNote {
    pub kind: OpenNoteKind,
    pub text: String,
    pub if_happens: Option<String>,
    pub checkpoint: Option<String>,
    pub passage: Option<NotePassage>,
}

#[derive(Clone, Debug)]
pub(super) struct StoredPassage {
    pub file_id: Uuid,
    pub version: u64,
    pub start: u64,
    pub end: u64,
    pub quote: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResultConfidence {
    pub level: ConfidenceLevel,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TombstoneDeliverableRole {
    Link,
    Requested,
    Supporting,
}

impl TombstoneDeliverableRole {
    fn from_db(value: &str) -> Result<Self, anyhow::Error> {
        match value {
            "link" => Ok(Self::Link),
            "requested" => Ok(Self::Requested),
            "supporting" => Ok(Self::Supporting),
            other => Err(anyhow::anyhow!(
                "Invalid deliverable tombstone role: {other}"
            )),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ResultDeliverableTombstone {
    pub key: String,
    pub short_link: Option<String>,
    pub name: String,
    pub role: TombstoneDeliverableRole,
    pub tombstone: String,
    pub tombstone_code: String,
    pub tombstone_values: Map<String, Value>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub enum ResultDeliverable {
    File(Box<SpaceFileSummary>),
    Tombstone(ResultDeliverableTombstone),
}

impl ConfidenceLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::High => "high",
            Self::Low => "low",
            Self::Medium => "medium",
        }
    }
}

impl TryFrom<&str> for ConfidenceLevel {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "high" => Ok(Self::High),
            "low" => Ok(Self::Low),
            "medium" => Ok(Self::Medium),
            _ => Err(DbErr::Type(format!("Invalid confidence level: {value}"))),
        }
    }
}

impl OpenNoteKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::WatchFor => "watch_for",
        }
    }
}

impl TryFrom<&str> for OpenNoteKind {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "note" => Ok(Self::Note),
            "watch_for" => Ok(Self::WatchFor),
            _ => Err(DbErr::Type(format!("Invalid open note kind: {value}"))),
        }
    }
}

impl ResultSection {
    pub const fn field_name(self) -> &'static str {
        match self {
            Self::Headline => "result.headline",
            Self::Deliverables => "result.deliverables",
            Self::Decisions => "result.decisions",
            Self::Verified => "result.verified",
            Self::Open => "result.open",
            Self::Next => "result.next",
            Self::Confidence => "result.confidence",
        }
    }
}

pub(super) struct PreparedResultSections {
    pub headline: Option<String>,
    pub decisions: Vec<DecisionInput>,
    pub verified: Vec<VerifiedItemInput>,
    pub open: Vec<OpenNoteInput>,
    pub next: Option<String>,
    pub confidence: Option<ResultConfidence>,
}

pub(super) fn validate_nonempty_no_nul(value: &str, field: &'static str) -> Result<(), TaskError> {
    reject_nul(value, || TaskTextError::NulByte)
        .map_err(|error| TaskError::Text { field, error })?;
    if value.trim().is_empty() {
        return Err(TaskError::Text {
            field,
            error: TaskTextError::Empty,
        });
    }
    Ok(())
}

pub(super) fn prepare_result_sections(
    key: &str,
    input: super::TaskResultInput,
    sanitizer: &mut TextSanitizer,
) -> Result<PreparedResultSections, TaskError> {
    let location = format!("{key}'s result");
    let draft = input.into_draft();
    let mut headline = draft.headline;
    sanitizer.clean_optional(&mut headline, &location);
    if let Some(headline) = &headline {
        validate_one_line_form(headline).map_err(|error| TaskError::Text {
            field: "result.headline",
            error,
        })?;
    }
    let decisions = prepare_decisions(draft.decisions, &location, sanitizer)?;
    let verified = prepare_verified_items(key, draft.verified, sanitizer)?;
    let open = prepare_open_notes(draft.open, &location, sanitizer)?;
    let next = clean_section_text(draft.next, (ResultSection::Next, &location), sanitizer)?;
    let confidence = prepare_confidence(draft.confidence, &location, sanitizer)?;
    Ok(PreparedResultSections {
        headline,
        decisions,
        verified,
        open,
        next,
        confidence,
    })
}

pub(super) fn decision_matches(
    item: &DecisionInput,
    row: &space_task_result_decision::Model,
) -> bool {
    item.choice == row.choice
        && item.reason == row.reason
        && item.alternatives_ruled_out == row.alternatives_ruled_out
        && item.dead_ends == row.dead_ends
}

pub(super) fn verified_matches(
    item: &VerifiedItemInput,
    row: &space_task_verified_item::Model,
) -> bool {
    item.what == row.what
        && item.outcome.as_str() == row.agent_outcome
        && item.evidence == row.evidence
}

pub(super) fn open_note_matches(
    item: &OpenNoteInput,
    row: &space_task_result_open_note::Model,
) -> bool {
    item.kind.as_str() == row.kind && item.text == row.text && item.if_happens == row.if_happens
}

pub(super) fn resolve_decision_checkpoints(
    incoming: &[DecisionInput],
    prior: &[space_task_result_decision::Model],
    latest_checkpoint: Option<Uuid>,
) -> Vec<Option<Uuid>> {
    resolve_checkpoints(
        incoming,
        prior,
        latest_checkpoint,
        decision_matches,
        |row| row.checkpoint_id,
    )
}

pub(super) fn resolve_verified_checkpoints(
    incoming: &[VerifiedItemInput],
    prior: &[space_task_verified_item::Model],
    latest_checkpoint: Option<Uuid>,
) -> Vec<Option<Uuid>> {
    resolve_checkpoints(
        incoming,
        prior,
        latest_checkpoint,
        verified_matches,
        |row| row.checkpoint_id,
    )
}

pub(super) fn resolve_open_note_checkpoints(
    incoming: &[OpenNoteInput],
    prior: &[space_task_result_open_note::Model],
    latest_checkpoint: Option<Uuid>,
) -> Vec<Option<Uuid>> {
    resolve_checkpoints(
        incoming,
        prior,
        latest_checkpoint,
        open_note_matches,
        |row| row.checkpoint_id,
    )
}

pub(super) async fn insert_decisions(
    transaction: &DatabaseTransaction,
    (tenant_id, result_id): (Uuid, Uuid),
    items: Vec<(DecisionInput, Option<Uuid>)>,
    created_at: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    let models = items
        .into_iter()
        .enumerate()
        .map(
            |(index, (item, checkpoint_id))| space_task_result_decision::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(tenant_id),
                task_result_id: Set(result_id),
                number: Set((index + 1) as i64),
                text_folded: Set(Some(folded_text([
                    Some(item.choice.as_str()),
                    item.reason.as_deref(),
                    item.alternatives_ruled_out.as_deref(),
                    item.dead_ends.as_deref(),
                ]))),
                choice: Set(item.choice),
                reason: Set(item.reason),
                alternatives_ruled_out: Set(item.alternatives_ruled_out),
                dead_ends: Set(item.dead_ends),
                checkpoint_id: Set(checkpoint_id),
                created_at: Set(created_at),
            },
        )
        .collect();
    TaskResultDecisionRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(models)
        .await?;
    Ok(())
}

pub(super) async fn insert_open_notes(
    transaction: &DatabaseTransaction,
    (tenant_id, result_id): (Uuid, Uuid),
    items: Vec<(OpenNoteInput, Option<Uuid>, Option<ResolvedPassage>)>,
    created_at: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    let models = items
        .into_iter()
        .enumerate()
        .map(|(index, (item, checkpoint_id, resolved))| {
            let (passage_file_id, passage_version, passage_start, passage_end, passage_quote) =
                match (item.passage, resolved) {
                    (Some(passage), Some(resolved)) => (
                        Some(resolved.file_id),
                        Some(resolved.version),
                        Some(resolved.start),
                        Some(resolved.end),
                        Some(passage.quote),
                    ),
                    _ => (None, None, None, None, None),
                };
            space_task_result_open_note::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(tenant_id),
                task_result_id: Set(result_id),
                number: Set((index + 1) as i64),
                kind: Set(item.kind.as_str().to_owned()),
                text_folded: Set(Some(folded_text([
                    Some(item.text.as_str()),
                    item.if_happens.as_deref(),
                ]))),
                text: Set(item.text),
                if_happens: Set(item.if_happens),
                passage_file_id: Set(passage_file_id),
                passage_version: Set(passage_version),
                passage_start: Set(passage_start),
                passage_end: Set(passage_end),
                passage_quote: Set(passage_quote),
                checkpoint_id: Set(checkpoint_id),
                created_at: Set(created_at),
            }
        })
        .collect();
    TaskResultOpenNoteRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(models)
        .await?;
    Ok(())
}

pub(super) async fn snapshot_deliverables(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    result_id: Uuid,
    created_at: DateTimeWithTimeZone,
) -> Result<(Vec<Uuid>, HashMap<Uuid, i64>), TaskError> {
    let files = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed_for_task_shared(task.space_id, task.id)
        .await?;
    let versions = FileVisibility::load(transaction, &files).await?;
    let mut version_ids = Vec::new();
    let mut file_numbers = HashMap::new();
    let models = files
        .into_iter()
        .filter(|file| versions.deliverable(file))
        .enumerate()
        .map(|(index, file)| {
            let version = versions.version(file.id);
            version_ids.extend(version.map(|row| row.id));
            file_numbers.insert(file.id, file.number);
            space_task_result_deliverable::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(task.tenant_id),
                task_result_id: Set(result_id),
                position: Set((index + 1) as i64),
                file_id: Set(Some(file.id)),
                file_number: Set(file.number),
                file_version_number: Set(version.and_then(|row| row.version_number)),
                tombstone_code: Set(None),
                tombstone_values: Set(None),
                deleted_name: Set(None),
                role: Set(if file.link_address.is_some() {
                    "link".to_owned()
                } else {
                    file.role.unwrap_or_else(|| "requested".to_owned())
                }),
                created_at: Set(created_at),
            }
        })
        .collect();
    TaskResultDeliverableRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(models)
        .await?;
    Ok((version_ids, file_numbers))
}

pub(super) async fn load_decisions_for_results<C: ConnectionTrait>(
    connection: &C,
    result_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<DecisionItem>>, TaskError> {
    if result_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = TaskResultDecisionRepository::builder()
        .connection(connection)
        .build()
        .for_results(result_ids)
        .await?;
    let mut map: HashMap<Uuid, Vec<DecisionItem>> = HashMap::new();
    for row in rows {
        map.entry(row.task_result_id)
            .or_default()
            .push(DecisionItem {
                choice: row.choice,
                reason: row.reason,
                alternatives_ruled_out: row.alternatives_ruled_out,
                dead_ends: row.dead_ends,
                checkpoint: row.checkpoint_id.map(|id| id.to_string()),
            });
    }
    Ok(map)
}

pub(super) async fn load_open_notes_for_results<C: ConnectionTrait>(
    connection: &C,
    result_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<(OpenNote, Option<StoredPassage>)>>, TaskError> {
    if result_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = TaskResultOpenNoteRepository::builder()
        .connection(connection)
        .build()
        .for_results(result_ids)
        .await?;
    let mut map: HashMap<Uuid, Vec<(OpenNote, Option<StoredPassage>)>> = HashMap::new();
    for row in rows {
        let kind = OpenNoteKind::try_from(row.kind.as_str())?;
        let passage = match (
            row.passage_file_id,
            row.passage_version,
            row.passage_start,
            row.passage_end,
            row.passage_quote,
        ) {
            (Some(file_id), Some(version), Some(start), Some(end), Some(quote)) => {
                Some(StoredPassage {
                    file_id,
                    version: u64::try_from(version).map_err(anyhow::Error::from)?,
                    start: u64::try_from(start).map_err(anyhow::Error::from)?,
                    end: u64::try_from(end).map_err(anyhow::Error::from)?,
                    quote,
                })
            }
            _ => None,
        };
        map.entry(row.task_result_id).or_default().push((
            OpenNote {
                kind,
                text: row.text,
                if_happens: row.if_happens,
                checkpoint: row.checkpoint_id.map(|id| id.to_string()),
                passage: None,
            },
            passage,
        ));
    }
    Ok(map)
}

pub(super) fn place_passages(
    notes: Vec<(OpenNote, Option<StoredPassage>)>,
    deliverables: &[ResultDeliverable],
) -> Vec<OpenNote> {
    notes
        .into_iter()
        .map(|(mut note, stored)| {
            if let Some(stored) = stored {
                let file_id = stored.file_id.to_string();
                let summary = deliverables
                    .iter()
                    .find_map(|deliverable| match deliverable {
                        ResultDeliverable::File(summary)
                            if summary.file.id == file_id
                                && summary.file.version == Some(stored.version) =>
                        {
                            Some(summary)
                        }
                        _ => None,
                    });
                if let Some(summary) = summary {
                    note.passage = Some(NotePassage {
                        file: PassageFile {
                            id: summary.file.id.clone(),
                            key: summary.file.key.clone(),
                            short_link: summary.file.short_link.clone(),
                            name: summary.name.clone(),
                        },
                        version: stored.version,
                        lines: PassageLines {
                            start: stored.start,
                            end: stored.end,
                        },
                        quote: stored.quote,
                    });
                }
            }
            note
        })
        .collect()
}

pub(super) async fn load_deliverables_for_results<C: ConnectionTrait>(
    connection: &C,
    (tenant_id, space_id, reader): (&str, Uuid, Option<&Caller>),
    (task_numbers, agents, settings): (
        &HashMap<Uuid, i64>,
        &HashMap<Uuid, String>,
        &crate::LibrarySettings,
    ),
    results: &[space_task_result::Model],
    mut note_file: impl FnMut(Uuid, Uuid, Option<Uuid>),
) -> Result<HashMap<Uuid, Vec<ResultDeliverable>>, TaskError> {
    let drafts = results
        .iter()
        .filter(|row| row.version == 0 && row.checkpoint_id.is_none())
        .collect::<Vec<_>>();
    let mut map = load_draft_deliverables(
        connection,
        (tenant_id, space_id, reader),
        (task_numbers, agents, settings),
        &drafts,
        &mut note_file,
    )
    .await?;
    let done = results
        .iter()
        .filter(|row| row.version > 0 || row.checkpoint_id.is_some())
        .collect::<Vec<_>>();
    map.extend(
        load_done_deliverables(
            connection,
            (tenant_id, reader.is_none()),
            (task_numbers, agents, settings),
            &done,
            &mut note_file,
        )
        .await?,
    );
    Ok(map)
}

pub(super) fn empty_sections_for(result: &super::TaskResult) -> Vec<ResultSection> {
    let mut empty = Vec::new();
    if result.headline.is_none() {
        empty.push(ResultSection::Headline);
    }
    if result.deliverables.is_empty() {
        empty.push(ResultSection::Deliverables);
    }
    if result.decisions.is_empty() {
        empty.push(ResultSection::Decisions);
    }
    if result.verified.is_empty() {
        empty.push(ResultSection::Verified);
    }
    if result.open.is_empty() {
        empty.push(ResultSection::Open);
    }
    if result.next.is_none() {
        empty.push(ResultSection::Next);
    }
    if result.confidence.is_none() {
        empty.push(ResultSection::Confidence);
    }
    empty
}

fn prepare_decisions(
    items: Vec<DecisionInput>,
    location: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<Vec<DecisionInput>, TaskError> {
    let mut prepared = Vec::with_capacity(items.len());
    for item in items {
        let choice = clean_required_text(item.choice, "result.decisions", location, sanitizer)?;
        let reason = clean_optional_text(item.reason, "result.decisions", location, sanitizer)?;
        let alternatives_ruled_out = clean_optional_text(
            item.alternatives_ruled_out,
            "result.decisions",
            location,
            sanitizer,
        )?;
        let dead_ends =
            clean_optional_text(item.dead_ends, "result.decisions", location, sanitizer)?;
        prepared.push(DecisionInput {
            choice,
            reason,
            alternatives_ruled_out,
            dead_ends,
        });
    }
    Ok(prepared)
}

fn prepare_open_notes(
    items: Vec<OpenNoteInput>,
    location: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<Vec<OpenNoteInput>, TaskError> {
    let mut prepared = Vec::with_capacity(items.len());
    for item in items {
        let text = clean_required_text(item.text, "result.open", location, sanitizer)?;
        let if_happens = clean_optional_text(item.if_happens, "result.open", location, sanitizer)?;
        if if_happens.is_some() && item.kind != OpenNoteKind::WatchFor {
            return Err(TaskError::Validation {
                field: "result.open",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-if-happens-watch-for"),
            });
        }
        let passage = match item.passage {
            Some(passage) => {
                let quote = clean_required_text(passage.quote, "result.open", location, sanitizer)?;
                validate_one_line_form(&quote).map_err(|error| TaskError::Text {
                    field: "result.open",
                    error,
                })?;
                Some(NotePassageInput {
                    file: passage.file,
                    version: passage.version,
                    start: passage.start,
                    end: passage.end,
                    quote,
                })
            }
            None => None,
        };
        prepared.push(OpenNoteInput {
            kind: item.kind,
            text,
            if_happens,
            passage,
        });
    }
    Ok(prepared)
}

fn prepare_confidence(
    confidence: Option<ResultConfidence>,
    location: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<Option<ResultConfidence>, TaskError> {
    let Some(confidence) = confidence else {
        return Ok(None);
    };
    let reason = clean_required_text(confidence.reason, "result.confidence", location, sanitizer)?;
    Ok(Some(ResultConfidence {
        level: confidence.level,
        reason,
    }))
}

fn clean_section_text(
    text: Option<String>,
    (section, location): (ResultSection, &str),
    sanitizer: &mut TextSanitizer,
) -> Result<Option<String>, TaskError> {
    let Some(text) = text else {
        return Ok(None);
    };
    let clean = clean_required_text(text, section.field_name(), location, sanitizer)?;
    Ok(Some(clean))
}

fn clean_required_text(
    mut value: String,
    field: &'static str,
    location: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<String, TaskError> {
    reject_nul(&value, || TaskTextError::NulByte)
        .map_err(|error| TaskError::Text { field, error })?;
    sanitizer.clean(&mut value, location);
    if value.trim().is_empty() {
        return Err(TaskError::Text {
            field,
            error: TaskTextError::Empty,
        });
    }
    Ok(value)
}

fn clean_optional_text(
    value: Option<String>,
    field: &'static str,
    location: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<Option<String>, TaskError> {
    value
        .map(|text| clean_required_text(text, field, location, sanitizer))
        .transpose()
}

pub(super) fn check_section_limit(
    key: &str,
    section: ResultSection,
    actual: usize,
    limit: usize,
) -> Result<(), TaskError> {
    if actual > limit {
        return Err(TaskError::ResultSectionTooLong {
            key: key.to_owned(),
            section,
            actual,
            limit,
        });
    }
    Ok(())
}

pub(super) fn char_count(text: Option<&str>) -> usize {
    text.map_or(0, |value| value.chars().count())
}

fn resolve_checkpoints<I, P>(
    incoming: &[I],
    prior: &[P],
    latest_checkpoint: Option<Uuid>,
    matches: impl Fn(&I, &P) -> bool,
    prior_cp: impl Fn(&P) -> Option<Uuid>,
) -> Vec<Option<Uuid>> {
    let mut used = vec![false; prior.len()];
    incoming
        .iter()
        .map(|item| {
            if let Some((idx, prior_row)) = prior
                .iter()
                .enumerate()
                .find(|(idx, row)| !used[*idx] && matches(item, row))
            {
                used[idx] = true;
                prior_cp(prior_row)
            } else {
                latest_checkpoint
            }
        })
        .collect()
}

async fn load_draft_deliverables<C: ConnectionTrait>(
    connection: &C,
    (tenant_id, space_id, reader): (&str, Uuid, Option<&Caller>),
    (task_numbers, agents, settings): (
        &HashMap<Uuid, i64>,
        &HashMap<Uuid, String>,
        &crate::LibrarySettings,
    ),
    drafts: &[&space_task_result::Model],
    note_file: &mut impl FnMut(Uuid, Uuid, Option<Uuid>),
) -> Result<HashMap<Uuid, Vec<ResultDeliverable>>, TaskError> {
    let draft_ids: HashMap<_, _> = drafts.iter().map(|row| (row.task_id, row.id)).collect();
    let files = AgentFileRepository::builder()
        .connection(connection)
        .build()
        .completed_for_tasks(space_id, draft_ids.keys().copied().collect())
        .await?;
    let versions = FileVisibility::load(connection, &files).await?;
    let people = deliverable_people_for_files(
        connection,
        tenant_id,
        &files,
        versions.rows(),
        reader.is_none(),
    )
    .await?;
    let turned_down = TurnedDown::load(connection, &files).await?;
    let reports = LinkReports::load(connection, &files).await?;
    let owned_agents;
    let agents = if files
        .iter()
        .filter_map(|row| row.agent_id)
        .any(|id| !agents.contains_key(&id))
    {
        owned_agents = agent_names_for_reader(connection, &[space_id], reader).await?;
        &owned_agents
    } else {
        agents
    };
    let mut map = HashMap::<_, Vec<_>>::new();
    for file in files.into_iter().filter(|file| versions.deliverable(file)) {
        if let Some(task_id) = file.task_id
            && let Some(result_id) = draft_ids.get(&task_id)
        {
            let number = task_number(task_numbers, task_id)?;
            let version = versions.version(file.id);
            note_file(*result_id, file.id, version.map(|row| row.id));
            let id = file.id;
            let mut summary = file_deliverable(version, file, number, agents, (&people, settings))?;
            turned_down.mark(id, &mut summary.file);
            reports.mark(id, &mut summary.file);
            map.entry(*result_id)
                .or_default()
                .push(ResultDeliverable::File(Box::new(summary)));
        }
    }
    Ok(map)
}

async fn load_done_deliverables<C: ConnectionTrait>(
    connection: &C,
    (tenant_id, export): (&str, bool),
    (task_numbers, agents, settings): (
        &HashMap<Uuid, i64>,
        &HashMap<Uuid, String>,
        &crate::LibrarySettings,
    ),
    done: &[&space_task_result::Model],
    note_file: &mut impl FnMut(Uuid, Uuid, Option<Uuid>),
) -> Result<HashMap<Uuid, Vec<ResultDeliverable>>, TaskError> {
    let results: HashMap<_, _> = done.iter().map(|row| (row.id, *row)).collect();
    let rows = TaskResultDeliverableRepository::builder()
        .connection(connection)
        .build()
        .for_results(&results.keys().copied().collect::<Vec<_>>())
        .await?;
    let file_ids: BTreeSet<_> = rows.iter().filter_map(|row| row.file_id).collect();
    let files = AgentFileRepository::builder()
        .connection(connection)
        .build()
        .by_ids(&file_ids.into_iter().collect::<Vec<_>>())
        .await?;
    let versions = load_snapshot_versions(connection, &rows).await?;
    let people =
        deliverable_people_for_files(connection, tenant_id, &files, versions.values(), export)
            .await?;
    let covered = snapshot_tombstones(connection, &files, versions.values()).await?;
    let turned_down = TurnedDown::load(connection, &files).await?;
    let reports = LinkReports::load(connection, &files).await?;
    let by_people = load_deliverable_people(connection, tenant_id, &rows, export).await?;
    let file_map: HashMap<_, _> = files.into_iter().map(|file| (file.id, file)).collect();
    let mut map = HashMap::<_, Vec<_>>::new();
    for row in rows {
        let result_id = row.task_result_id;
        let entry = if let Some(file_id) = row.file_id {
            let file = file_map
                .get(&file_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Missing deliverable file {file_id}"))?;
            let result = results.get(&result_id).ok_or_else(|| {
                anyhow::anyhow!("Missing deliverable task for result {result_id}")
            })?;
            let number = task_number(task_numbers, result.task_id)?;
            let version = row
                .file_version_number
                .and_then(|number| versions.get(&(file_id, number)));
            let tombstone = FileVisibility::tombstone_at(&file, version, &covered);
            if tombstone.is_some() || (file.link_address.is_none() && version.is_none()) {
                covered_deliverable(&row, tombstone, (&file, version, &people))?
            } else {
                note_file(result_id, file.id, version.map(|row| row.id));
                let mut summary =
                    file_deliverable(version, file, number, agents, (&people, settings))?;
                turned_down.mark(file_id, &mut summary.file);
                reports.mark(file_id, &mut summary.file);
                ResultDeliverable::File(Box::new(summary))
            }
        } else {
            tombstone_deliverable(row, &by_people)?
        };
        map.entry(result_id).or_default().push(entry);
    }
    Ok(map)
}

async fn deliverable_people_for_files<'a, C: ConnectionTrait>(
    connection: &C,
    tenant_id: &str,
    files: &[space_agent_file::Model],
    versions: impl IntoIterator<Item = &'a space_agent_file_version::Model>,
    export: bool,
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    let mut loaded = file_person_names(connection, tenant_id, files, versions).await?;
    if export {
        for row in files {
            if let Some(id) = row.recorded_for_person_id {
                loaded
                    .entry(id.to_string())
                    .or_insert_with(|| ("a former member".to_owned(), true));
            }
        }
    }
    Ok(loaded)
}

async fn load_deliverable_people<C: ConnectionTrait>(
    connection: &C,
    tenant_id: &str,
    rows: &[space_task_result_deliverable::Model],
    export: bool,
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    let by_ids: Vec<String> = rows
        .iter()
        .filter(|row| {
            row.file_id.is_none() && row.tombstone_code.as_deref() != Some(FILE_GONE_ERASED)
        })
        .filter_map(|row| row.tombstone_values.as_ref()?.get("by_id")?.as_str())
        .map(str::to_owned)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if by_ids.is_empty() {
        return Ok(HashMap::new());
    }
    if export {
        let uuids: Vec<Uuid> = by_ids
            .iter()
            .filter_map(|id| Uuid::parse_str(id).ok())
            .collect();
        return load_export_people(connection, tenant_id, uuids).await;
    }
    people_with_former(connection, tenant_id, &by_ids).await
}

async fn load_snapshot_versions(
    connection: &impl ConnectionTrait,
    rows: &[space_task_result_deliverable::Model],
) -> Result<HashMap<(Uuid, i64), space_agent_file_version::Model>, DbErr> {
    let pairs = rows
        .iter()
        .filter_map(|row| Some((row.file_id?, row.file_version_number?)))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    AgentFileVersionRepository::builder()
        .connection(connection)
        .build()
        .by_file_and_numbers(&pairs)
        .await
}

fn task_number(task_numbers: &HashMap<Uuid, i64>, task_id: Uuid) -> Result<i64, TaskError> {
    task_numbers
        .get(&task_id)
        .copied()
        .ok_or_else(|| anyhow::anyhow!("Missing task number for {task_id}").into())
}

fn file_deliverable(
    version: Option<&space_agent_file_version::Model>,
    file: space_agent_file::Model,
    number: i64,
    agents: &HashMap<Uuid, String>,
    (people, settings): (&HashMap<String, (String, bool)>, &crate::LibrarySettings),
) -> Result<SpaceFileSummary, TaskError> {
    file_summary(file, version, number, (agents, people), settings).map_err(deliverable_file_error)
}

async fn snapshot_tombstones<'a>(
    connection: &impl ConnectionTrait,
    files: &[space_agent_file::Model],
    versions: impl Iterator<Item = &'a space_agent_file_version::Model>,
) -> Result<HashMap<Scope, (&'static str, DateTime<FixedOffset>)>, DbErr> {
    let scopes = files
        .iter()
        .flat_map(|file| file_scopes(file.tenant_id, file))
        .chain(versions.map(|row| Scope {
            kind: ScopeKind::Version,
            id: row.id,
        }));
    FileVisibility::load_covered(connection, scopes).await
}

fn apply_deleted_version_values(
    version_row: &space_agent_file_version::Model,
    people: &HashMap<String, (String, bool)>,
    values: &mut Map<String, Value>,
    line_values: &mut Map<String, Value>,
) {
    if let Some(by_id) = version_row.deleted_by {
        values.insert("by_id".into(), Value::String(by_id.to_string()));
        if let Some((by, former)) = people.get(&by_id.to_string()) {
            values.insert("by".into(), Value::String(by.clone()));
            if *former {
                values.insert("by_former".into(), Value::Bool(true));
            }
            line_values.insert("by".into(), Value::String(former_person_name(by, *former)));
        }
    }
    if let Some(reason) = &version_row.delete_reason {
        values.insert("reason".into(), Value::String(reason.clone()));
        line_values.insert("reason".into(), Value::String(reason.clone()));
    }
}

fn covered_deliverable(
    row: &space_task_result_deliverable::Model,
    tombstone: Option<(&str, Option<DateTime<FixedOffset>>)>,
    (file, version_row, people): (
        &space_agent_file::Model,
        Option<&space_agent_file_version::Model>,
        &HashMap<String, (String, bool)>,
    ),
) -> Result<ResultDeliverable, TaskError> {
    let (code, erased_at) = tombstone.unwrap_or((FILE_GONE_DELETED, None));
    let version = row
        .file_version_number
        .and_then(|number| u64::try_from(number).ok())
        .filter(|number| *number > 0);
    let mut values = erased_values(version, erased_at);
    let mut line_values = values.clone();
    let name = if code == FILE_GONE_DELETED {
        if let Some(row) = version_row {
            apply_deleted_version_values(row, people, &mut values, &mut line_values);
        }
        file_display_name(file)
    } else {
        "File".to_owned()
    };
    Ok(ResultDeliverable::Tombstone(ResultDeliverableTombstone {
        key: format_key(KeyKind::File, row.file_number),
        short_link: None,
        name,
        role: TombstoneDeliverableRole::from_db(&row.role)?,
        tombstone: gone_line(code, &line_values).english(),
        tombstone_code: code.to_owned(),
        tombstone_values: values,
    }))
}

fn tombstone_deliverable(
    row: space_task_result_deliverable::Model,
    by_people: &HashMap<String, (String, bool)>,
) -> Result<ResultDeliverable, TaskError> {
    let code = row
        .tombstone_code
        .ok_or_else(|| anyhow::anyhow!("Missing deliverable tombstone code"))?;
    let mut values = row
        .tombstone_values
        .and_then(|value| match value {
            Value::Object(map) => Some(map),
            _ => None,
        })
        .unwrap_or_default();
    values.remove("by");
    values.remove("by_former");
    if let Some(version) = row
        .file_version_number
        .and_then(|number| u64::try_from(number).ok())
        .filter(|number| *number > 0)
    {
        values.insert("version".to_owned(), Value::Number(version.into()));
    }
    let mut line_values = values.clone();
    if code == FILE_GONE_ERASED {
        values.remove("by_id");
        line_values.remove("by_id");
    } else if let Some((name, former)) = values
        .get("by_id")
        .and_then(Value::as_str)
        .and_then(|id| by_people.get(id))
    {
        values.insert("by".to_owned(), Value::String(name.clone()));
        if *former {
            values.insert("by_former".to_owned(), Value::Bool(true));
        }
        line_values.insert(
            "by".to_owned(),
            Value::String(former_person_name(name, *former)),
        );
    }
    Ok(ResultDeliverable::Tombstone(ResultDeliverableTombstone {
        key: format_key(KeyKind::File, row.file_number),
        short_link: None,
        tombstone: gone_line(&code, &line_values).english(),
        tombstone_code: code,
        tombstone_values: values,
        name: row.deleted_name.unwrap_or_else(|| "File".to_owned()),
        role: TombstoneDeliverableRole::from_db(&row.role)?,
    }))
}

pub(super) async fn attach_single_evidence_tombstone<C: ConnectionTrait>(
    connection: &C,
    tenant_id: &str,
    result_id: Uuid,
    item: &mut VerifiedItem,
) -> Result<(), TaskError> {
    let Some(key) = item.evidence_file_key.as_deref() else {
        return Ok(());
    };
    let Some(number) = parse_key(KeyKind::File, key) else {
        return Ok(());
    };
    let Some(row) = TaskResultDeliverableRepository::builder()
        .connection(connection)
        .build()
        .for_result_and_number(result_id, number)
        .await?
    else {
        return Ok(());
    };
    item.evidence_tombstone = row_tombstone(connection, tenant_id, row).await?;
    Ok(())
}

async fn row_tombstone<C: ConnectionTrait>(
    connection: &C,
    tenant_id: &str,
    row: space_task_result_deliverable::Model,
) -> Result<Option<ResultDeliverableTombstone>, TaskError> {
    let deliverable = if let Some(file_id) = row.file_id {
        let files = AgentFileRepository::builder()
            .connection(connection)
            .build()
            .by_ids(&[file_id])
            .await?;
        let Some(file) = files.first() else {
            return Ok(None);
        };
        let versions = load_snapshot_versions(connection, from_ref(&row)).await?;
        let covered = snapshot_tombstones(connection, &files, versions.values()).await?;
        let version = row
            .file_version_number
            .and_then(|number| versions.get(&(file_id, number)));
        let tombstone = FileVisibility::tombstone_at(file, version, &covered);
        if tombstone.is_none() && (file.link_address.is_some() || version.is_some()) {
            return Ok(None);
        }
        let people = file_person_names(connection, tenant_id, &files, versions.values()).await?;
        covered_deliverable(&row, tombstone, (file, version, &people))?
    } else {
        let by_people =
            load_deliverable_people(connection, tenant_id, from_ref(&row), false).await?;
        tombstone_deliverable(row, &by_people)?
    };
    Ok(match deliverable {
        ResultDeliverable::Tombstone(tombstone) => Some(tombstone),
        ResultDeliverable::File(_) => None,
    })
}

fn deliverable_file_error(error: AgentFileError) -> TaskError {
    match error {
        AgentFileError::Database(db) => TaskError::Database(db),
        other => TaskError::Internal(anyhow::anyhow!(other)),
    }
}
