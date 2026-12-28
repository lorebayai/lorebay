use std::str;

use imara_diff::{Algorithm, Diff, InternedInput, Token};
use lorebay_storage::StorageError;
use lorebay_types::character_hidden_runs;
use serde::Serialize;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::{FileAt, collect_stream, content_address, version_bytes};
use super::agent_files::file_display_name;
use super::agent_names::agent_names_for_caller;
use super::file_scan::{classify_file_kind, is_own_text, is_text_byte};
use super::key::{KeyKind, format_key};
use super::space_files::{FileVersion, file_history, space_file_at};
use crate::entity::space_agent_file_version as version;
use crate::repository::AgentFileVersionRepository;
use crate::{AgentFileError, CallTarget, Caller, FileStreams, LibraryState, OperationHandle};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CompareFile<'a> {
    pub at: FileAt<'a>,
    pub from: i64,
    pub to: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileComparison {
    pub id: Uuid,
    pub namespace_id: Uuid,
    pub space_id: Uuid,
    pub key: String,
    pub name: String,
    pub from: FileComparisonSide,
    pub to: FileComparisonSide,
    pub difference: Option<String>,
    pub unavailable: Option<FileComparisonUnavailable>,
    pub largest: Option<u64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileComparisonSide {
    #[serde(flatten)]
    pub version: FileVersion,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_runs: Option<u64>,
}

#[derive(Clone, Copy, Debug, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FileComparisonUnavailable {
    Deleted,
    NotText,
    TooLarge,
}

/// Compares stored text for a person who can read both sides, returning a tombstone if either was deleted.
pub async fn compare_file(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    input: CompareFile<'_>,
) -> Result<FileComparison, AgentFileError> {
    let (answer, rows) = comparison_inputs(state, caller, &input).await?;
    let [Some(from), Some(to)] = rows else {
        return Ok(answer);
    };
    if answer.unavailable.is_some() {
        return Ok(answer);
    }
    let kind = classify_file_kind(&answer.name);
    let difference = match tokio::try_join!(
        comparison_bytes(streams, &from),
        comparison_bytes(streams, &to)
    ) {
        Ok((before, after)) => spawn_blocking(move || {
            comparison_text(&before, kind)
                .zip(comparison_text(&after, kind))
                .map(|(before, after)| {
                    (
                        text_difference(before, after),
                        character_hidden_runs(before).len() as u64,
                        character_hidden_runs(after).len() as u64,
                    )
                })
        })
        .await
        .map_err(|error| AgentFileError::Internal(error.into())),
        Err(error) => Err(error),
    };
    let space = answer.space_id.to_string();
    let file = answer.id.to_string();
    let pinned = CompareFile {
        at: FileAt {
            space: &space,
            file: &file,
        },
        ..input
    };
    let (mut current, _) = comparison_inputs(state, caller, &pinned).await?;
    if current.unavailable.is_some() {
        return Ok(current);
    }
    if let Some((difference, from_hidden, to_hidden)) = difference? {
        current.difference = Some(difference);
        current.from.hidden_runs = Some(from_hidden);
        current.to.hidden_runs = Some(to_hidden);
    } else {
        current.unavailable = Some(FileComparisonUnavailable::NotText);
    }
    Ok(current)
}

async fn comparison_inputs(
    state: &LibraryState,
    caller: &Caller,
    input: &CompareFile<'_>,
) -> Result<(FileComparison, [Option<version::Model>; 2]), AgentFileError> {
    state
        .run_read(
            caller,
            "get_file_compare",
            CallTarget::Space(input.at.space),
            async |handle| {
                let parent = space_file_at(handle, caller, input.at.clone()).await?;
                caller.person()?;
                let tx = handle.transaction();
                let names = agent_names_for_caller(tx, &[parent.space_id], caller).await?;
                let (history, _, _) = file_history(state, tx, (&parent, None), &names).await?;
                let base = content_address(
                    handle,
                    caller,
                    &parent,
                    &state.settings().authorization_server,
                    "content",
                )
                .await?;
                let (from, old) =
                    comparison_side(handle, &history, (&base, parent.id), (input.from, "from"))
                        .await?;
                let (to, new) =
                    comparison_side(handle, &history, (&base, parent.id), (input.to, "to")).await?;
                let name = file_display_name(&parent);
                let limit = state.settings().core.files.largest_comparison;
                let unavailable = comparison_unavailable(&name, [&old, &new], limit);
                Ok((
                    FileComparison {
                        id: parent.id,
                        namespace_id: parent.tenant_id,
                        space_id: parent.space_id,
                        key: format_key(KeyKind::File, parent.number),
                        name,
                        from,
                        to,
                        difference: None,
                        unavailable,
                        largest: matches!(unavailable, Some(FileComparisonUnavailable::TooLarge))
                            .then_some(limit),
                    },
                    [old, new],
                ))
            },
        )
        .await
}

async fn comparison_side(
    handle: OperationHandle<'_>,
    history: &[FileVersion],
    (base, file): (&str, Uuid),
    (number, field): (i64, &'static str),
) -> Result<(FileComparisonSide, Option<version::Model>), AgentFileError> {
    let version = history
        .iter()
        .find(|version| {
            let found = match version {
                FileVersion::Live { number, .. } => *number,
                FileVersion::Erased(erased) => erased.number,
            };
            i64::try_from(found) == Ok(number)
        })
        .ok_or(AgentFileError::InvalidVersion(field))?
        .clone();
    if matches!(version, FileVersion::Erased(_)) {
        return Ok((
            FileComparisonSide {
                version,
                download: None,
                hidden_runs: None,
            },
            None,
        ));
    }
    let row = AgentFileVersionRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_file_and_number(file, number)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let side = FileComparisonSide {
        version,
        download: Some(format!("{base}?v={number}")),
        hidden_runs: row.hidden_runs.and_then(|count| u64::try_from(count).ok()),
    };
    Ok((side, Some(row)))
}

fn comparison_unavailable(
    name: &str,
    rows: [&Option<version::Model>; 2],
    limit: u64,
) -> Option<FileComparisonUnavailable> {
    let [Some(before), Some(after)] = rows else {
        return Some(FileComparisonUnavailable::Deleted);
    };
    let kind = classify_file_kind(name);
    if !is_own_text(kind) && kind != "other" {
        return Some(FileComparisonUnavailable::NotText);
    }
    [before, after]
        .iter()
        .any(|row| row.size.is_some_and(|size| size as u64 > limit))
        .then_some(FileComparisonUnavailable::TooLarge)
}

async fn comparison_bytes(
    streams: &FileStreams,
    row: &version::Model,
) -> Result<Vec<u8>, AgentFileError> {
    let size = usize::try_from(row.size.ok_or(StorageError::Corrupt)?)
        .map_err(|_| StorageError::Corrupt)?;
    let bytes = collect_stream(version_bytes(streams, row).await?, size).await?;
    if bytes.len() != size {
        return Err(StorageError::Corrupt.into());
    }
    Ok(bytes)
}

fn comparison_text<'a>(bytes: &'a [u8], kind: &str) -> Option<&'a str> {
    let readable = if kind == "other" {
        bytes.iter().copied().all(is_text_byte)
    } else {
        !bytes.contains(&0)
    };
    readable.then(|| str::from_utf8(bytes).ok()).flatten()
}

fn text_difference(before: &str, after: &str) -> String {
    let input = InternedInput::new(before, after);
    let diff = Diff::compute(Algorithm::Histogram, &input);
    let mut output = String::new();
    let mut cursor = 0;
    for hunk in diff.hunks() {
        let old = hunk.before.start as usize..hunk.before.end as usize;
        let new = hunk.after.start as usize..hunk.after.end as usize;
        mark_lines(&mut output, "  ", &input.before[cursor..old.start], &input);
        cursor = old.end;
        mark_lines(&mut output, "- ", &input.before[old], &input);
        mark_lines(&mut output, "+ ", &input.after[new], &input);
    }
    mark_lines(&mut output, "  ", &input.before[cursor..], &input);
    output
}

fn mark_lines(output: &mut String, prefix: &str, lines: &[Token], input: &InternedInput<&str>) {
    for &token in lines {
        let line = input.interner[token];
        output.push_str(prefix);
        output.push_str(line.strip_suffix('\n').unwrap_or(line));
        output.push('\n');
    }
}
