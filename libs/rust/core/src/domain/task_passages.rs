use std::collections::HashMap;
use std::slice::from_ref;
use std::str;

use aho_corasick::Anchored;
use aho_corasick::automaton::Automaton;
use aho_corasick::nfa::contiguous::NFA;
use futures_util::TryStreamExt;
use lorebay_messages::message;
use lorebay_storage::StorageError;
use lorebay_types::TextHiddenRun;
use sea_orm::DatabaseTransaction;
use thiserror::Error;
use uuid::Uuid;

use super::agent_file_stores::{FileTextRef, TextsStream, read_texts_stream, scanned_text_ref};
use super::file_scan::{classify_file_kind, is_own_text};
use super::key::{ItemRef, KeyKind, format_key};
use super::space_files::FileVisibility;
use super::space_state::space_hold_at;
use super::stored::stored_id;
use super::task_access::{TaskAction, check_task_party};
use super::task_input::validate_one_line;
use super::task_leases::{task_claim, task_episodes};
use super::task_result_sections::prepare_result_sections;
use super::{
    NotePassageInput, OpenNoteInput, PASSAGE_QUOTE_MAX_CHARACTERS, TaskError, TaskResultInput,
    TaskTarget,
};
use crate::entity::{space_agent_file, space_agent_file_version, space_task};
use crate::operation::OperationAccess;
use crate::repository::{AgentFileRepository, SpaceRepository};
use crate::{
    AgentFileError, Caller, FileStreams, LibraryState, TextSanitizer, WriteOperation, messages,
};

#[derive(Debug, Error)]
pub enum TaskPassageError {
    #[error(
        "Nothing was recorded. Note {note}'s quote is on {count} lines of {file} v{version} ({lines}). Quote more words to pick one, or give version and lines."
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
        "Nothing was recorded. Note {note}'s quote doesn't appear in {file} v{version}. Copy an exact line or phrase from the file, or give version and lines."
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

/// Finds the current version and line number for any passage in `result` that omits `lines`.
///
/// Checks `operation` with `CallerPolicy` and skips blob reads when the space or task would refuse.
pub async fn resolve_result_passages(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    operation: WriteOperation,
    target: TaskTarget<'_>,
    result: &mut TaskResultInput,
) -> Result<(), TaskError> {
    if !result.needs_passage_lookup() {
        return Ok(());
    }
    let pending = state
        .run_read(caller, operation, target.into(), async |handle| {
            let access = OperationAccess::Read(handle);
            let (task, _) =
                check_task_party(access, caller, target.check(TaskAction::Change)).await?;
            if !can_lookup_passages(state, handle.transaction(), caller, &task).await? {
                return Ok(Vec::new());
            }
            let task_key = format_key(KeyKind::Task, task.number);
            prepare_result_sections(&task_key, result.clone(), &mut TextSanitizer::new())?;
            collect_pending_quotes(handle.transaction(), &task, result.open()).await
        })
        .await?;
    let max_listed = state.settings().core.passage_lines_named.get();
    // Read blob storage after the read transaction ends so SQLite cannot deadlock in key lookup.
    for file in pending {
        let resolved = find_unique_quote_lines(streams, &file, max_listed).await?;
        for (note_index, line) in resolved {
            if let Some(passage) = result.open_mut()[note_index].passage.as_mut() {
                passage.version = Some(file.version);
                passage.start = Some(line);
                passage.end = Some(line);
            }
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) struct ResolvedPassage {
    pub file_id: Uuid,
    pub version: i64,
    pub start: i64,
    pub end: i64,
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

struct PendingFile {
    file_key: String,
    version: i64,
    text_ref: FileTextRef,
    quotes: Vec<PendingQuote>,
}

struct PendingQuote {
    note_index: usize,
    quote: String,
}

struct StreamState {
    raw_offset: u64,
    active_end: u64,
    text_len: u64,
    line_number: i64,
    line_buf: Vec<u8>,
    tail_keep: usize,
}

struct PatternState {
    seen_on_line: bool,
    matching_lines: usize,
    lines: Vec<i64>,
}

struct ScanContext<'a> {
    automaton: &'a NFA,
    patterns: Vec<PatternState>,
    dirty: Vec<usize>,
    max_listed: usize,
}

fn needs_line_lookup(passage: &NotePassageInput) -> bool {
    passage.version.is_none() && passage.start.is_none() && passage.end.is_none()
}

async fn can_lookup_passages(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<bool, TaskError> {
    let held = matches!(task.state.as_str(), "working" | "waiting")
        && task.holder.is_some()
        && task.holder == caller.agent_id();
    if !held {
        return Ok(false);
    }
    let space = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .live_by_id(&task.space_id.to_string())
        .await?;
    let Some(space) = space.filter(|space| space.state == "active") else {
        return Ok(false);
    };
    if space_hold_at(transaction, &space).await?.is_some() {
        return Ok(false);
    }
    if task.state != "working" {
        return Ok(true);
    }
    let now = state.now_millis()?;
    let episodes = task_episodes(transaction, from_ref(task))
        .await?
        .remove(&task.space_id)
        .unwrap_or_default();
    let grace = state.settings().core.task_timers.lapse;
    let claim = task_claim(task, now, &episodes, grace)?;
    Ok(!claim.is_some_and(|c| {
        c.grace_ends_at
            .is_some_and(|end| now >= end.timestamp_millis())
    }))
}

async fn collect_pending_quotes(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    notes: &[OpenNoteInput],
) -> Result<Vec<PendingFile>, TaskError> {
    let files = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed_for_task(task.space_id, task.id)
        .await?;
    let versions = FileVisibility::load(transaction, &files).await?;
    let task_key = format_key(KeyKind::Task, task.number);
    let mut sanitizer = TextSanitizer::new();
    let mut by_file: HashMap<Uuid, usize> = HashMap::new();
    let mut pending: Vec<PendingFile> = Vec::new();
    for (index, note) in notes.iter().enumerate() {
        let Some(passage) = note.passage.as_ref().filter(|p| needs_line_lookup(p)) else {
            continue;
        };
        let quote = clean_search_quote(&task_key, index + 1, &passage.quote, &mut sanitizer)?;
        let (file, version, number) =
            validate_passage_file(&files, &versions, (&task_key, index + 1), passage)?;
        let slot = if let Some(&slot) = by_file.get(&file.id) {
            slot
        } else {
            let text_ref = scanned_text_ref(version)
                .map_err(|error| anyhow::anyhow!(error))?
                .ok_or_else(|| anyhow::anyhow!("Missing stored text for {}", file.id))?;
            let slot = pending.len();
            pending.push(PendingFile {
                file_key: format_key(KeyKind::File, file.number),
                version: number,
                text_ref,
                quotes: Vec::new(),
            });
            by_file.insert(file.id, slot);
            slot
        };
        pending[slot].quotes.push(PendingQuote {
            note_index: index,
            quote,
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

async fn find_unique_quote_lines(
    streams: &FileStreams,
    file: &PendingFile,
    max_listed: usize,
) -> Result<Vec<(usize, i64)>, TaskError> {
    let (unique_quotes, pattern_for_quote, tail_keep) = unique_quote_patterns(&file.quotes);
    let automaton = NFA::new(&unique_quotes).map_err(|error| anyhow::anyhow!(error))?;
    let (location, size, chain) = &file.text_ref;
    let key = streams
        .keys
        .for_read(chain)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    let mut texts = read_texts_stream(streams, &key, (location, *size), None)
        .await
        .map_err(|error| anyhow::anyhow!(error))?;
    let patterns = scan_stream_for_quotes(
        &mut texts,
        (&automaton, unique_quotes.len(), tail_keep),
        max_listed,
    )
    .await
    .map_err(|error| anyhow::anyhow!(error))?;
    resolve_pattern_lines(file, &pattern_for_quote, &patterns)
}

fn unique_quote_patterns(quotes: &[PendingQuote]) -> (Vec<&str>, Vec<usize>, usize) {
    let mut pattern_ids: HashMap<&str, usize> = HashMap::new();
    let mut unique_quotes: Vec<&str> = Vec::new();
    let mut pattern_for_quote = Vec::with_capacity(quotes.len());
    let mut tail_keep = 0_usize;
    for item in quotes {
        let id = if let Some(&id) = pattern_ids.get(item.quote.as_str()) {
            id
        } else {
            let id = unique_quotes.len();
            unique_quotes.push(&item.quote);
            pattern_ids.insert(&item.quote, id);
            tail_keep = tail_keep.max(item.quote.len().saturating_sub(1));
            id
        };
        pattern_for_quote.push(id);
    }
    (unique_quotes, pattern_for_quote, tail_keep)
}

fn resolve_pattern_lines(
    file: &PendingFile,
    pattern_for_quote: &[usize],
    patterns: &[PatternState],
) -> Result<Vec<(usize, i64)>, TaskError> {
    let mut resolved = Vec::with_capacity(file.quotes.len());
    for (item, &pattern_id) in file.quotes.iter().zip(pattern_for_quote) {
        let pattern = &patterns[pattern_id];
        let line = match pattern.matching_lines {
            0 => {
                return Err(TaskPassageError::NotFound {
                    note: item.note_index + 1,
                    file: file.file_key.clone(),
                    version: file.version as u64,
                }
                .into());
            }
            1 => pattern.lines[0],
            count => {
                return Err(TaskPassageError::Ambiguous {
                    note: item.note_index + 1,
                    file: file.file_key.clone(),
                    version: file.version as u64,
                    count,
                    lines: format_line_list(&pattern.lines, count),
                }
                .into());
            }
        };
        resolved.push((item.note_index, line));
    }
    Ok(resolved)
}

async fn scan_stream_for_quotes(
    texts: &mut TextsStream,
    (automaton, pattern_count, tail_keep): (&NFA, usize, usize),
    max_listed: usize,
) -> Result<Vec<PatternState>, AgentFileError> {
    let mut state = StreamState {
        raw_offset: 0,
        active_end: 0,
        text_len: texts.len,
        line_number: 1,
        line_buf: Vec::new(),
        tail_keep,
    };
    let mut scan = ScanContext {
        automaton,
        patterns: (0..pattern_count)
            .map(|_| PatternState {
                seen_on_line: false,
                matching_lines: 0,
                lines: Vec::new(),
            })
            .collect(),
        dirty: Vec::new(),
        max_listed,
    };
    let mut runs = Vec::new();
    while let Some(chunk) = texts.bytes.try_next().await? {
        let end = state.raw_offset + chunk.len() as u64;
        texts.runs.read_through(&mut runs, end).await?;
        let mut run_index = 0_usize;
        consume_chunk(&chunk, (&runs, &mut run_index), &mut state, &mut scan)?;
        runs.drain(..run_index);
    }
    if state.raw_offset != state.text_len {
        return Err(StorageError::Corrupt.into());
    }
    if !state.line_buf.is_empty() || !scan.dirty.is_empty() {
        flush_line(&mut state, &mut scan)?;
    }
    Ok(scan.patterns)
}

// Preserves LF bytes inside hidden runs so reported line numbers stay aligned with text_lines.
fn consume_chunk(
    chunk: &[u8],
    (runs, run_index): (&[TextHiddenRun], &mut usize),
    state: &mut StreamState,
    scan: &mut ScanContext<'_>,
) -> Result<(), StorageError> {
    for &byte in chunk {
        let pos = state.raw_offset;
        state.raw_offset += 1;
        while let Some(run) = runs.get(*run_index)
            && run.start <= pos
        {
            if run.end < run.start || run.end > state.text_len {
                return Err(StorageError::Corrupt);
            }
            state.active_end = state.active_end.max(run.end);
            *run_index += 1;
        }
        if byte == b'\n' {
            flush_line(state, scan)?;
        } else if pos >= state.active_end {
            state.line_buf.push(byte);
            if state.line_buf.len() >= LINE_FLUSH_BYTES {
                flush_prefix(state, scan)?;
            }
        }
    }
    Ok(())
}

fn flush_prefix(state: &mut StreamState, scan: &mut ScanContext<'_>) -> Result<(), StorageError> {
    let valid_len = match str::from_utf8(&state.line_buf) {
        Ok(_) => state.line_buf.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(_) => return Err(StorageError::Corrupt),
    };
    if valid_len <= state.tail_keep {
        return Ok(());
    }
    let safe_end = valid_len - state.tail_keep;
    let text = str::from_utf8(&state.line_buf[..valid_len]).map_err(|_| StorageError::Corrupt)?;
    let drain_to = text.floor_char_boundary(safe_end);
    mark_matches(scan, text)?;
    state.line_buf.drain(..drain_to);
    Ok(())
}

fn flush_line(state: &mut StreamState, scan: &mut ScanContext<'_>) -> Result<(), StorageError> {
    let raw = state
        .line_buf
        .strip_suffix(b"\r")
        .unwrap_or(&state.line_buf);
    let line = str::from_utf8(raw).map_err(|_| StorageError::Corrupt)?;
    mark_matches(scan, line)?;
    for id in scan.dirty.drain(..) {
        let pattern = &mut scan.patterns[id];
        pattern.seen_on_line = false;
        pattern.matching_lines += 1;
        if pattern.lines.len() < scan.max_listed {
            pattern.lines.push(state.line_number);
        }
    }
    state.line_number += 1;
    state.line_buf.clear();
    Ok(())
}

fn mark_matches(scan: &mut ScanContext<'_>, text: &str) -> Result<(), StorageError> {
    let mut state = scan
        .automaton
        .start_state(Anchored::No)
        .map_err(|error| StorageError::Other(error.into()))?;
    for &byte in text.as_bytes() {
        state = scan.automaton.next_state(Anchored::No, state, byte);
        if !scan.automaton.is_match(state) {
            continue;
        }
        // Contiguous NFA states list matches longest first, so once one is seen, shorter suffixes ending here are seen too.
        for index in 0..scan.automaton.match_len(state) {
            let id = scan.automaton.match_pattern(state, index).as_usize();
            if scan.patterns[id].seen_on_line {
                break;
            }
            scan.patterns[id].seen_on_line = true;
            scan.dirty.push(id);
        }
    }
    Ok(())
}

fn format_line_list(lines: &[i64], matching_lines: usize) -> String {
    let shown = lines
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    if matching_lines > lines.len() {
        format!("lines {shown}, and {} more", matching_lines - lines.len())
    } else {
        format!("lines {shown}")
    }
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
            detail: message!(messages, "core-validation-failed-passage-lines-required"),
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

const LINE_FLUSH_BYTES: usize = 4096;
