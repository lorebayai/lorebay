use std::ffi::OsStr;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use bytes::BufMut;
use cfb::CompoundFile;
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::convert::{ConvertError, Converted, failed};
use crate::job::{ConvertLimits, SandboxJob};
use crate::lines::LineLimits;
use crate::odf::{self, OdfText, SheetCells, TextSink};
use crate::pack::{Pack, write_pack};
use crate::text::{lines_text, table_text};
use crate::tool::{SCRATCH, TOOL_LIMIT, Tool, ToolExit, read_capped, write_source};
use crate::wire::JSON;
use crate::{Extract, Facts, FileKind, RenditionKind, pdf, places};

/// The first page or slide as LibreOffice lays it out, in PNG at 240, 480 and 960 px wide. The facts give the largest's
/// size and the page count.
pub(crate) fn still(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    pdf::still(&converted_pdf(source, job)?)
}

/// Each page or slide as LibreOffice lays it out, sized as `pdf::pages` sizes them. The facts give the page count and,
/// for a deck of up to 500 slides, each slide's hash.
pub(crate) fn pages(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let pdf = converted_pdf(source, job)?;
    match job.file_kind {
        FileKind::Slides => pdf::slide_pages(&pdf, job),
        _ => pdf::pages(&pdf, job, None),
    }
}

/// The file's text, its hash, its hidden runs and where each page, slide or sheet starts, as `Extract` JSON with no
/// facts; a document's places are null when their LibreOffice run passes 40 seconds after `started`. Fails when the
/// text and its runs cannot fit the bound, or the JSON passes it.
pub(crate) fn extract(
    source: &[u8],
    job: &SandboxJob,
    started: Instant,
) -> Result<Converted, ConvertError> {
    let flat = flat_file(source, job)?;
    let odf = read_within_bound(&flat, job)?;
    let places = match job.file_kind {
        FileKind::Document => document_places(&flat, &odf.paragraph_starts, started, &job.limits)?,
        _ => Some(odf.places),
    };
    let extract = Extract::builder()
        .text_sha256(sha256_hex(&odf.text.kept))
        .text(odf.text.kept)
        .hidden_runs(odf.runs)
        .places(places)
        .build();
    Ok(Converted::builder()
        .pack(capped_json(&extract, job.bound)?)
        .facts(Facts::default())
        .build())
}

/// The file's text as JSON in one `text` part: a document's or deck's numbered lines with Core's hidden runs marked, or
/// a spreadsheet's sheets with those runs cut out, whose facts give its sheet count and first sheet's rows and columns.
/// With the job's `text_sha256`, refuses as `TextChanged` unless the whole text hashes to it.
pub(crate) fn text(source: &[u8], job: &SandboxJob) -> Result<Converted, ConvertError> {
    let keep = match job.text_sha256 {
        Some(_) => usize::try_from(HASHED_KEEP).map_err(failed)?,
        None => job.limits.output.text_size + TEXT_KEEP_PAST,
    };
    let odf = odf::read_flat(&flat_file(source, job)?, job.file_kind, keep, &job.limits)?;
    if let Some(expected) = &job.text_sha256 {
        check_unchanged(&odf.text, expected)?;
    }
    let (json, facts) = match job.file_kind {
        FileKind::Spreadsheet => (
            table_text(&odf, &job.hidden_runs)?,
            sheet_facts(&odf.sheets)?,
        ),
        _ => {
            let limits = LineLimits::builder()
                .max_bytes(job.limits.output.text_size)
                .max_lines(job.limits.output.text_lines)
                .build();
            let lines = lines_text(&odf, &job.hidden_runs, limits)?;
            (lines, Facts::default())
        }
    };
    let mut pack = Pack::default();
    pack.part(TEXT_PART, JSON, json);
    Ok(Converted::builder()
        .pack(write_pack(pack).map_err(failed)?)
        .facts(facts)
        .build())
}

/// Converts `input` with LibreOffice to `format`, a file extension optionally followed by `:` and a filter, within
/// `limit`; answers the output's path in `/scratch/out`. Fails when LibreOffice's last run does not succeed or writes
/// no output.
pub(crate) fn convert_with(
    input: &Path,
    format: &str,
    limit: Duration,
    limits: &ConvertLimits,
) -> Result<PathBuf, ConvertError> {
    let started = Instant::now();
    let mut exit = soffice(input, format, limit, limits)?;
    // A fresh profile's first start asks for a restart, which LibreOffice's own launcher gives it.
    if exit.code == Some(RESTART_REQUESTED) {
        let left = limit.saturating_sub(started.elapsed());
        exit = soffice(input, format, left, limits)?;
    }
    if !exit.success {
        return Err(exit.failed(&format!("LibreOffice {}", exit.ending())));
    }
    let output = output_path(input, format)?;
    if !output.is_file() {
        return Err(exit.failed(&format!("LibreOffice wrote no {}", output.display())));
    }
    Ok(output)
}

/// Refuses an encrypted OOXML file, which is an OLE compound file holding an `EncryptedPackage` stream, and an ODF
/// package whose manifest gives encryption data.
pub(crate) fn check_unlocked(source: &[u8]) -> Result<(), ConvertError> {
    if ooxml_encrypted(source) || odf_encrypted(source) {
        return Err(ConvertError::PasswordProtected);
    }
    Ok(())
}

const ENCRYPTED_PACKAGE: &str = "/EncryptedPackage";
const ENCRYPTION_DATA: &[u8] = b"encryption-data";
const FLAT_DECK: &str = "fodp";
const FLAT_SHEET: &str = "fods";
const FLAT_TEXT: &str = "fodt";
// No extract answers a longer text, so a hashed text is read whole whenever an extract could match it.
const HASHED_KEEP: u64 = RenditionKind::Extract.bound_limit();
const MANIFEST: &str = "META-INF/manifest.xml";
// A manifest lists one line a part, so a real one is a few KiB; the cap bounds what a hostile one costs.
const MANIFEST_LIMIT: u64 = 1 << 20;
const MARKED: &str = "marked.fodt";
// The least JSON a hidden run takes: `{"start":0,"end":1,"kind":"off_page"}`.
const MIN_RUN_BYTES: u64 = 37;
const OLE_MAGIC: &[u8] = &[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const OUT_DIR: &str = "/scratch/out";
const PDF: &str = "pdf";
// Bookmarks become named destinations, each giving the page its paragraph starts on.
const PLACES_PDF: &str = r#"pdf:writer_pdf_Export:{"ExportBookmarksToPDFDestination":{"type":"boolean","value":"true"}}"#;
// LibreOffice seeds RAND() and RANDBETWEEN() afresh at each start; this seeds them alike, so conversions agree.
const REPEATABLE_RANDOM: &str = "SAL_RAND_REPEATABLE";
const REPEATABLE_RANDOM_ON: &str = "1";
// The exit code by which LibreOffice asks its launcher to start it again.
const RESTART_REQUESTED: i32 = 81;
// Debian's `/usr/bin/soffice` starts this from a launcher, so a kill past the limit would end only the launcher.
const SOFFICE: &str = "/usr/lib/libreoffice/program/soffice.bin";
const SOFFICE_FLAGS: [&str; 7] = [
    "--headless",
    "--norestore",
    "--nologo",
    "--nodefault",
    "--nolockcheck",
    "--nofirststartwizard",
    "-env:UserInstallation=file:///scratch/office",
];
// Past the bytes the lines form shows, so the line break ending its last shown line is kept too.
const TEXT_KEEP_PAST: usize = 100_000;
const TEXT_PART: &str = "text";
// LibreOffice sizes its thread pool by the host's cores, not by the sandbox's CPUs and processes.
const THREADS_VARIABLE: &str = "MAX_CONCURRENCY";
const ZIP_MAGIC: &[u8] = b"PK\x03\x04";

fn converted_pdf(source: &[u8], job: &SandboxJob) -> Result<Vec<u8>, ConvertError> {
    check_unlocked(source)?;
    let input = write_source(source, job.extension.as_deref())?;
    let pdf = convert_with(&input, PDF, TOOL_LIMIT, &job.limits)?;
    read_capped(&pdf, job.limits.pdf_size)
}

/// Converts the unlocked source with LibreOffice to its kind's flat ODF.
fn flat_file(source: &[u8], job: &SandboxJob) -> Result<PathBuf, ConvertError> {
    check_unlocked(source)?;
    let input = write_source(source, job.extension.as_deref())?;
    let format = flat_format(job.file_kind)?;
    convert_with(&input, format, TOOL_LIMIT, &job.limits)
}

fn flat_format(file_kind: FileKind) -> Result<&'static str, ConvertError> {
    match file_kind {
        FileKind::Document => Ok(FLAT_TEXT),
        FileKind::Slides => Ok(FLAT_DECK),
        FileKind::Spreadsheet => Ok(FLAT_SHEET),
        other => Err(failed(format!("{other:?} has no flat ODF form"))),
    }
}

/// Reads the flat file's text, keeping up to the bound; fails when the text and the least JSON its hidden runs take
/// already pass the bound, before any JSON is written.
fn read_within_bound(flat: &Path, job: &SandboxJob) -> Result<OdfText, ConvertError> {
    let odf = odf::read_flat(
        flat,
        job.file_kind,
        usize::try_from(job.bound).map_err(failed)?,
        &job.limits,
    )?;
    let runs = u64::try_from(odf.runs.len()).map_err(failed)?;
    let least = odf
        .text
        .len
        .saturating_add(runs.saturating_mul(MIN_RUN_BYTES));
    if least > job.bound {
        return Err(failed(format!(
            "the text's {} bytes and its {runs} hidden runs pass the bound of {}",
            odf.text.len, job.bound
        )));
    }
    Ok(odf)
}

/// The sheet count and the first sheet's used rows and columns.
fn sheet_facts(sheets: &[SheetCells]) -> Result<Facts, ConvertError> {
    let first = sheets.first();
    Ok(Facts {
        sheets: Some(u32::try_from(sheets.len()).map_err(failed)?),
        rows: first.map(|sheet| sheet.rows_total),
        columns: first.map(|sheet| sheet.columns_total),
        ..Facts::default()
    })
}

/// Where each page starts, from LibreOffice's layout of the flat file with each paragraph bookmarked; None when that
/// layout passes 40 seconds after `started`, which leaves the extract time to answer within its 45 seconds.
fn document_places(
    flat: &Path,
    paragraph_starts: &[u64],
    started: Instant,
    limits: &ConvertLimits,
) -> Result<Option<Vec<u64>>, ConvertError> {
    let left = || TOOL_LIMIT.saturating_sub(started.elapsed());
    if left().is_zero() {
        return Ok(None);
    }
    let marked = Path::new(SCRATCH).join(MARKED);
    places::mark_paragraphs(flat, &marked)?;
    let limit = left();
    if limit.is_zero() {
        return Ok(None);
    }
    let output = match convert_with(&marked, PLACES_PDF, limit, limits) {
        Err(ConvertError::TimedOut(_)) => return Ok(None),
        output => output?,
    };
    let pdf = read_capped(&output, limits.pdf_size)?;
    places::page_places(&pdf, paragraph_starts).map(Some)
}

/// Refuses a text that is not whole or does not hash to `expected`, since the hidden runs came from another text.
fn check_unchanged(text: &TextSink, expected: &str) -> Result<(), ConvertError> {
    if text.whole() && sha256_hex(&text.kept) == expected {
        return Ok(());
    }
    Err(ConvertError::TextChanged)
}

fn sha256_hex(text: &str) -> String {
    Sha256::digest(text)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Serializes `extract` into at most `bound + 1` bytes, so an answer past the bound fails without being built whole.
fn capped_json(extract: &Extract, bound: u64) -> Result<Vec<u8>, ConvertError> {
    let cap = usize::try_from(bound.saturating_add(1)).map_err(failed)?;
    let mut writer = Vec::new().limit(cap).writer();
    serde_json::to_writer(&mut writer, extract).map_err(|error| {
        if error.is_io() {
            failed(format!("the extract passes its bound of {bound} bytes"))
        } else {
            failed(error)
        }
    })?;
    Ok(writer.into_inner().into_inner())
}

fn soffice(
    input: &Path,
    format: &str,
    limit: Duration,
    limits: &ConvertLimits,
) -> Result<ToolExit, ConvertError> {
    Tool::new(SOFFICE)
        .args(SOFFICE_FLAGS)
        .args(["--convert-to", format, "--outdir", OUT_DIR])
        .args([input.as_os_str()])
        .env(THREADS_VARIABLE, &limits.threads.to_string())
        .env(REPEATABLE_RANDOM, REPEATABLE_RANDOM_ON)
        .run(limit, limits.tool_poll)
}

fn output_path(input: &Path, format: &str) -> Result<PathBuf, ConvertError> {
    let stem = input
        .file_stem()
        .ok_or_else(|| failed("the input has no file name"))?;
    let extension = format
        .split_once(':')
        .map_or(format, |(extension, _)| extension);
    let mut name = stem.to_os_string();
    name.push(".");
    name.push(OsStr::new(extension));
    Ok(Path::new(OUT_DIR).join(name))
}

fn ooxml_encrypted(source: &[u8]) -> bool {
    source.starts_with(OLE_MAGIC)
        && CompoundFile::open(Cursor::new(source))
            .is_ok_and(|file| file.is_stream(ENCRYPTED_PACKAGE))
}

fn odf_encrypted(source: &[u8]) -> bool {
    if !source.starts_with(ZIP_MAGIC) {
        return false;
    }
    let Ok(mut archive) = ZipArchive::new(Cursor::new(source)) else {
        return false;
    };
    let Ok(manifest) = archive.by_name(MANIFEST) else {
        return false;
    };
    let mut head = Vec::new();
    manifest.take(MANIFEST_LIMIT).read_to_end(&mut head).is_ok()
        && head
            .windows(ENCRYPTION_DATA.len())
            .any(|window| window == ENCRYPTION_DATA)
}
