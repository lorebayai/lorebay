use sea_orm::DatabaseTransaction;
use thiserror::Error;
use uuid::Uuid;

use super::file_scan::{classify_file_kind, is_own_text};
use super::key::{ItemRef, KeyKind, format_key};
use super::space_files::FileVisibility;
use super::stored::stored_id;
use super::{NotePassageInput, OpenNoteInput, TaskError};
use crate::entity::{space_agent_file, space_task};
use crate::repository::AgentFileRepository;

#[derive(Debug, Error)]
pub enum TaskPassageError {
    #[error(
        "Nothing was recorded. Note {note}'s passage names a file {task} didn't store. Name one of {task}'s own files."
    )]
    NotDeliverable { note: usize, task: String },
    #[error(
        "Nothing was recorded. {file} is {label}, so note {note}'s passage can't name its lines. Say where to look in the note instead."
    )]
    NotText {
        note: usize,
        file: String,
        label: &'static str,
    },
    #[error("{}", out_of_range_sentence((*note, file, *version, *lines, *start, *end)))]
    OutOfRange {
        note: usize,
        file: String,
        version: u64,
        lines: i64,
        start: i64,
        end: i64,
    },
    #[error(
        "Nothing was recorded. {task}'s result has {file} at v{holds}, and note {note}'s passage names v{given}. Name lines of v{holds}."
    )]
    VersionMismatch {
        note: usize,
        task: String,
        file: String,
        holds: u64,
        given: i64,
    },
}

impl TaskPassageError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::NotDeliverable { .. } => "task.passage_not_deliverable",
            Self::NotText { .. } => "task.passage_not_text",
            Self::VersionMismatch { .. } => "task.passage_version_mismatch",
            Self::OutOfRange { .. } => "task.passage_out_of_range",
        }
    }
}

pub(super) async fn check_passages(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    notes: &[OpenNoteInput],
) -> Result<Vec<Option<Uuid>>, TaskError> {
    if !notes.iter().any(|note| note.passage.is_some()) {
        return Ok(vec![None; notes.len()]);
    }
    let files = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed_for_task(task.space_id, task.id)
        .await?;
    let versions = FileVisibility::load(transaction, &files).await?;
    let task_key = format_key(KeyKind::Task, task.number);
    let mut file_ids = Vec::with_capacity(notes.len());
    for (index, note) in notes.iter().enumerate() {
        let Some(passage) = &note.passage else {
            file_ids.push(None);
            continue;
        };
        file_ids.push(Some(check_note_passage(
            &files,
            &versions,
            (&task_key, index + 1),
            passage,
        )?));
    }
    Ok(file_ids)
}

fn check_note_passage(
    files: &[space_agent_file::Model],
    versions: &FileVisibility,
    (task_key, note_number): (&str, usize),
    passage: &NotePassageInput,
) -> Result<Uuid, TaskError> {
    let file = match ItemRef::parse(KeyKind::File, &passage.file) {
        ItemRef::Key(number) => files.iter().find(|file| file.number == number),
        ItemRef::Id(id) => stored_id(id).and_then(|id| files.iter().find(|file| file.id == id)),
    }
    .filter(|file| versions.visible(file))
    .ok_or_else(|| TaskPassageError::NotDeliverable {
        note: note_number,
        task: task_key.to_owned(),
    })?;
    let file_key = format_key(KeyKind::File, file.number);
    let label = if file.link_address.is_some() {
        Some("a link")
    } else {
        let file_name = file
            .file_name
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("Missing file name for {}", file.id))?;
        let kind = classify_file_kind(file_name);
        (!is_own_text(kind)).then(|| kind_label(kind))
    };
    if let Some(label) = label {
        return Err(TaskPassageError::NotText {
            note: note_number,
            file: file_key,
            label,
        }
        .into());
    }
    check_passage_lines(versions, file, (task_key, note_number), passage)
}

fn check_passage_lines(
    versions: &FileVisibility,
    file: &space_agent_file::Model,
    (task_key, note_number): (&str, usize),
    passage: &NotePassageInput,
) -> Result<Uuid, TaskError> {
    let file_key = format_key(KeyKind::File, file.number);
    let version = versions
        .version(file.id)
        .ok_or_else(|| anyhow::anyhow!("Missing deliverable version"))?;
    let number = version
        .version_number
        .ok_or_else(|| anyhow::anyhow!("Missing deliverable number"))?;
    if passage.version != number {
        return Err(TaskPassageError::VersionMismatch {
            note: note_number,
            task: task_key.to_owned(),
            file: file_key,
            holds: number as u64,
            given: passage.version,
        }
        .into());
    }
    let lines = version
        .text_lines
        .ok_or_else(|| anyhow::anyhow!("Missing line count for {}", file.id))?;
    if passage.end > lines {
        return Err(TaskPassageError::OutOfRange {
            note: note_number,
            file: file_key,
            version: number as u64,
            lines,
            start: passage.start,
            end: passage.end,
        }
        .into());
    }
    Ok(file.id)
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "pdf" => "a PDF",
        "image" => "an image",
        "svg" => "an SVG image",
        "document" => "a document",
        "slides" => "a slide deck",
        "spreadsheet" => "a spreadsheet",
        "video" => "a video",
        "audio" => "an audio file",
        "page" => "a web page",
        "archive" => "an archive",
        _ => "a file with no text",
    }
}

fn out_of_range_sentence(
    (note, file, version, lines, start, end): (usize, &str, u64, i64, i64, i64),
) -> String {
    if lines == 0 {
        return format!(
            "Nothing was recorded. {file} v{version} is empty, so note {note}'s passage can't name its lines. Say where to look in the note instead."
        );
    }
    let count = if lines == 1 {
        "1 line".to_owned()
    } else {
        format!("{lines} lines")
    };
    let span = if start == end {
        format!("line {start}")
    } else {
        format!("lines {start} to {end}")
    };
    format!(
        "Nothing was recorded. {file} v{version} has {count}, and note {note}'s passage names {span}. Name lines from 1 to {lines}."
    )
}
