use std::str;

use lorebay_storage::StorageError;
use lorebay_types::TextHiddenRun;
use sea_orm::DatabaseTransaction;
use thiserror::Error;
use uuid::Uuid;

use super::agent_file_stores::{FileTextRef, read_texts_prefix, scanned_text_ref};
use super::file_scan::{AGENT_TEXT_LIMIT, classify_file_kind, is_own_text, merged_hidden_spans};
use super::key::{ItemRef, KeyKind, format_key};
use super::space_files::FileVisibility;
use super::stored::stored_id;
use super::task_access::{TaskAction, check_task};
use super::task_input::validate_one_line;
use super::{
    NotePassageInput, OpenNoteInput, PASSAGE_QUOTE_MAX_CHARACTERS, TaskError, TaskResultInput,
    TaskTarget,
};
use crate::entity::{space_agent_file, space_agent_file_version, space_task};
use crate::operation::OperationAccess;
use crate::repository::AgentFileRepository;
use crate::{Caller, FileStreams, LibraryState, TextSanitizer};

const MAX_LISTED_LINES: usize = 10;

#[derive(Clone, Copy)]
pub(super) struct ResolvedPassage {
    pub file_id: Uuid,
    pub version: i64,
    pub start: i64,
    pub end: i64,
}

#[derive(Debug, Error)]
pub enum TaskPassageError {
    #[error(
        "Nothing was recorded. Note {note}'s quote appears {count} times in {file} v{version} (lines {lines}). Quote more words to pick one, or give lines."
    )]
    Ambiguous {
        note: usize,
        file: String,
        version: u64,
        count: usize,
        lines: String,
    },
    #[error(
        "Nothing was recorded. Note {note}'s passage names a file {task} didn't store. Name one of {task}'s own files."
    )]
    NotDeliverable { note: usize, task: String },
    #[error(
        "Nothing was recorded. Note {note}'s quote doesn't appear in {file} v{version}. Copy an exact line or phrase from the file, or give lines."
    )]
    NotFound {
        note: usize,
        file: String,
        version: u64,
    },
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
            Self::Ambiguous { .. } => "task.passage_ambiguous",
            Self::NotDeliverable { .. } => "task.passage_not_deliverable",
            Self::NotFound { .. } => "task.passage_quote_missing",
            Self::NotText { .. } => "task.passage_not_text",
            Self::VersionMismatch { .. } => "task.passage_version_mismatch",
            Self::OutOfRange { .. } => "task.passage_out_of_range",
        }
    }
}

struct PendingQuote {
    note_index: usize,
    file_key: String,
    version: i64,
    quote: String,
    text_ref: FileTextRef,
}

/// Finds the current version and line number for any passage in `result` that omits `lines`.
pub async fn resolve_result_passages(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    target: TaskTarget<'_>,
    result: &mut TaskResultInput,
) -> Result<(), TaskError> {
    if !result
        .open()
        .iter()
        .any(|note| note.passage.as_ref().is_some_and(needs_line_lookup))
    {
        return Ok(());
    }
    let pending = state
        .run_read(caller, "get_task", target.into(), async |handle| {
            let access = OperationAccess::Read(handle);
            let task = check_task(access, caller, target.check(TaskAction::Change)).await?;
            collect_pending_quotes(handle.transaction(), &task, result.open()).await
        })
        .await?;
    // Read blob storage after the read transaction ends so SQLite cannot deadlock in key lookup.
    for item in pending {
        let line = find_unique_quote_line(streams, &item).await?;
        if let Some(passage) = result.open_mut()[item.note_index].passage.as_mut() {
            passage.version = Some(item.version);
            passage.start = Some(line);
            passage.end = Some(line);
        }
    }
    Ok(())
}

fn needs_line_lookup(passage: &NotePassageInput) -> bool {
    passage.start.is_none() || passage.end.is_none()
}

async fn collect_pending_quotes(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    notes: &[OpenNoteInput],
) -> Result<Vec<PendingQuote>, TaskError> {
    let files = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed_for_task(task.space_id, task.id)
        .await?;
    let versions = FileVisibility::load(transaction, &files).await?;
    let task_key = format_key(KeyKind::Task, task.number);
    let mut sanitizer = TextSanitizer::new();
    let mut pending = Vec::new();
    for (index, note) in notes.iter().enumerate() {
        let Some(passage) = note.passage.as_ref().filter(|p| needs_line_lookup(p)) else {
            continue;
        };
        let quote = clean_search_quote(&task_key, index + 1, &passage.quote, &mut sanitizer)?;
        let (file, version, number) =
            validate_passage_file(&files, &versions, (&task_key, index + 1), passage)?;
        let text_ref = scanned_text_ref(version)
            .map_err(|error| anyhow::anyhow!(error))?
            .ok_or_else(|| anyhow::anyhow!("Missing stored text for {}", file.id))?;
        pending.push(PendingQuote {
            note_index: index,
            file_key: format_key(KeyKind::File, file.number),
            version: number,
            quote,
            text_ref,
        });
    }
    Ok(pending)
}

fn clean_search_quote(
    task_key: &str,
    note_number: usize,
    raw: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<String, TaskError> {
    let mut quote = raw.to_owned();
    let location = format!("{task_key}'s note {note_number} passage");
    sanitizer.clean(&mut quote, &location);
    validate_one_line(&quote, PASSAGE_QUOTE_MAX_CHARACTERS).map_err(|error| TaskError::Text {
        field: "result.open",
        error,
    })?;
    Ok(quote)
}

async fn find_unique_quote_line(
    streams: &FileStreams,
    item: &PendingQuote,
) -> Result<i64, TaskError> {
    let (location, size, chain) = &item.text_ref;
    let key = streams
        .keys
        .for_read(chain)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    let prefix = read_texts_prefix(streams, &key, (location, *size), AGENT_TEXT_LIMIT as u64)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    let raw = whole_characters(prefix.kept, prefix.len).map_err(|error| anyhow::anyhow!(error))?;
    let searchable =
        strip_keeping_newlines(&raw, &prefix.runs).map_err(|error| anyhow::anyhow!(error))?;
    let (count, lines) = find_quote_matches(&searchable, &item.quote);
    match count {
        0 => Err(TaskPassageError::NotFound {
            note: item.note_index + 1,
            file: item.file_key.clone(),
            version: item.version as u64,
        }
        .into()),
        1 => Ok(lines[0]),
        _ => Err(TaskPassageError::Ambiguous {
            note: item.note_index + 1,
            file: item.file_key.clone(),
            version: item.version as u64,
            count,
            lines: format_line_list(&lines),
        }
        .into()),
    }
}

fn whole_characters(mut kept: Vec<u8>, total_bytes: u64) -> Result<String, StorageError> {
    if let Err(error) = str::from_utf8(&kept)
        && error.error_len().is_none()
        && (kept.len() as u64) < total_bytes
    {
        kept.truncate(error.valid_up_to());
    }
    String::from_utf8(kept).map_err(|_| StorageError::Corrupt)
}

// Preserves LF bytes inside hidden runs so reported line numbers stay aligned with text_lines.
fn strip_keeping_newlines(raw: &str, runs: &[TextHiddenRun]) -> Result<String, StorageError> {
    let raw_len = raw.len() as u64;
    let clamped: Vec<TextHiddenRun> = runs
        .iter()
        .filter(|run| run.start < raw_len)
        .map(|run| TextHiddenRun {
            start: run.start,
            end: run.end.min(raw_len),
            kind: run.kind,
        })
        .collect();
    let merged = merged_hidden_spans(&clamped, raw_len).map_err(|_| StorageError::Corrupt)?;
    let mut out = String::with_capacity(raw.len());
    let mut pos = 0_usize;
    for span in merged {
        let start = usize::try_from(span.start).map_err(|_| StorageError::Corrupt)?;
        let end = usize::try_from(span.end).map_err(|_| StorageError::Corrupt)?;
        if start > pos {
            out.push_str(raw.get(pos..start).ok_or(StorageError::Corrupt)?);
        }
        let hidden = raw.get(start..end).ok_or(StorageError::Corrupt)?;
        out.extend(hidden.bytes().filter(|&b| b == b'\n').map(|_| '\n'));
        pos = end;
    }
    if pos < raw.len() {
        out.push_str(raw.get(pos..).ok_or(StorageError::Corrupt)?);
    }
    Ok(out)
}

fn find_quote_matches(text: &str, quote: &str) -> (usize, Vec<i64>) {
    if text.is_empty() {
        return (0, Vec::new());
    }
    let body = text.strip_suffix('\n').unwrap_or(text);
    let mut count = 0_usize;
    let mut lines = Vec::new();
    for (index, raw_line) in body.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let hits = line.match_indices(quote).count();
        if hits > 0 {
            count += hits;
            lines.push((index + 1) as i64);
        }
    }
    (count, lines)
}

fn format_line_list(lines: &[i64]) -> String {
    let shown = lines
        .iter()
        .take(MAX_LISTED_LINES)
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    if lines.len() > MAX_LISTED_LINES {
        format!("{shown}, and {} more", lines.len() - MAX_LISTED_LINES)
    } else {
        shown
    }
}

pub(super) async fn check_passages(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    notes: &[OpenNoteInput],
) -> Result<Vec<Option<ResolvedPassage>>, TaskError> {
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
    let mut resolved = Vec::with_capacity(notes.len());
    for (index, note) in notes.iter().enumerate() {
        let Some(passage) = &note.passage else {
            resolved.push(None);
            continue;
        };
        resolved.push(Some(check_note_passage(
            &files,
            &versions,
            (&task_key, index + 1),
            passage,
        )?));
    }
    Ok(resolved)
}

fn validate_passage_file<'a>(
    files: &'a [space_agent_file::Model],
    versions: &'a FileVisibility,
    (task_key, note_number): (&str, usize),
    passage: &NotePassageInput,
) -> Result<
    (
        &'a space_agent_file::Model,
        &'a space_agent_file_version::Model,
        i64,
    ),
    TaskError,
> {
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
    let version = versions
        .version(file.id)
        .ok_or_else(|| anyhow::anyhow!("Missing deliverable version"))?;
    let number = version
        .version_number
        .ok_or_else(|| anyhow::anyhow!("Missing deliverable number"))?;
    if let Some(given) = passage.version
        && given != number
    {
        return Err(TaskPassageError::VersionMismatch {
            note: note_number,
            task: task_key.to_owned(),
            file: file_key,
            holds: number as u64,
            given,
        }
        .into());
    }
    Ok((file, version, number))
}

fn check_note_passage(
    files: &[space_agent_file::Model],
    versions: &FileVisibility,
    (task_key, note_number): (&str, usize),
    passage: &NotePassageInput,
) -> Result<ResolvedPassage, TaskError> {
    let (file, version, number) =
        validate_passage_file(files, versions, (task_key, note_number), passage)?;
    let (Some(start), Some(end)) = (passage.start, passage.end) else {
        return Err(TaskError::Validation {
            field: "result.open",
            code: "required",
            detail: "Send lines.start and lines.end, or resolve the quote first.".into(),
        });
    };
    let file_key = format_key(KeyKind::File, file.number);
    let lines = version
        .text_lines
        .ok_or_else(|| anyhow::anyhow!("Missing line count for {}", file.id))?;
    if end > lines {
        return Err(TaskPassageError::OutOfRange {
            note: note_number,
            file: file_key,
            version: number as u64,
            lines,
            start,
            end,
        }
        .into());
    }
    Ok(ResolvedPassage {
        file_id: file.id,
        version: number,
        start,
        end,
    })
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
