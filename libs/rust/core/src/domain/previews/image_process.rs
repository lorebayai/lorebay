//! Converts images and SVGs, and draws the stills of text files, in a short-lived child process of the running
//! executable, so a crafted file fails its own preview and nothing else.

use std::env::{self, ArgsOs};
use std::future::ready;
use std::io::{self, Read, Write};
use std::iter::Skip;
use std::path::PathBuf;
use std::process::Stdio;

use anyhow::{Context, Result, anyhow, ensure};
use bytes::BytesMut;
use futures_util::{FutureExt, StreamExt, stream};
use lorebay_renderer::{Facts, RenditionKind};
use lorebay_storage::{ByteStream, StorageError};
use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use typed_builder::TypedBuilder;

use super::super::agent_file_stores::version_bytes;
use super::dispatch::AttemptFailure;
use super::kinds::{PreviewFileKind, rendition_name};
use super::renditions::{Rendition, RenditionStream};
use super::{image, svg, text_still};
use crate::entity::space_agent_file_version as version;
use crate::{FileSettings, FileStreams, PreviewWork};

/// What the child converts by, as the server that starts it was set.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ChildLimits {
    /// What one conversion's process may write to.
    pub memory: u64,
    pub cpu_seconds: u64,
    pub largest_source: u64,
    pub work: PreviewWork,
}

/// Runs the image converter when this process was started as Core's converter child, and answers `None` otherwise.
/// A Host calls it first in `main`, before it parses arguments, loads configuration or starts Tokio, and returns the
/// result when there is one. Without the call its image and SVG previews, and the stills of its text files, fail.
pub fn run_image_child() -> Option<Result<()>> {
    let mut arguments = env::args_os().skip(1);
    (arguments.next()? == CHILD_ARGUMENT).then(|| run_child(arguments))
}

/// A `still` or `display` of a version, converted in a child that ends with the stream of its pack.
pub(super) async fn convert(
    streams: &FileStreams,
    row: &version::Model,
    (kind, rendition): (PreviewFileKind, RenditionKind),
    files: &FileSettings,
) -> Result<RenditionStream, AttemptFailure> {
    let source = version_bytes(streams, row).await?;
    let limits = ChildLimits::builder()
        .memory(files.preview_memory)
        .cpu_seconds(files.preview_time.as_secs())
        .largest_source(files.largest_preview)
        .work(files.preview_work)
        .build();
    let mut child = Command::new(program().map_err(failed)?)
        .args([CHILD_ARGUMENT, kind.as_str(), rendition_name(rendition)])
        .arg(serde_json::to_string(&limits).map_err(failed)?)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(failed)?;
    let (stdin, stdout) = child
        .stdin
        .take()
        .zip(child.stdout.take())
        .ok_or_else(|| failed(anyhow!("the image child has no pipes")))?;
    let mut stdout = BufReader::new(stdout);
    // Only storage ends the exchange early: a broken answer waits for the exit status that explains it.
    let ((), head) = tokio::try_join!(send(source, stdin), async {
        Ok(read_head(&mut stdout).await)
    })?;
    let head = match head {
        Ok(Some(head)) => head,
        unanswered => {
            exited(child).await.map_err(failed)?;
            return Err(unanswered.err().unwrap_or(AttemptFailure::OverBound));
        }
    };
    Ok(RenditionStream {
        parts: head.parts,
        size: head.size as u64,
        bytes: output(stdout, child),
        facts: ready(Ok(head.facts)).boxed(),
    })
}

/// The child's first line, in JSON; the pack's `size` bytes follow it.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Head {
    size: usize,
    parts: u32,
    facts: Facts,
}

// No Host takes an argument of this name, and a test harness refuses it.
const CHILD_ARGUMENT: &str = "--lorebay-image-child";
const HEAD_LIMIT: u64 = 4_096;
const OUTPUT_CHUNK: usize = 65_536;

fn run_child(mut arguments: Skip<ArgsOs>) -> Result<()> {
    let kind = arguments
        .next()
        .and_then(|kind| PreviewFileKind::parse(kind.to_str()?))
        .context("the image child takes a file kind")?;
    let rendition = arguments
        .next()
        .context("the image child takes a rendition")?;
    let limits: ChildLimits = arguments
        .next()
        .and_then(|limits| serde_json::from_str(limits.to_str()?).ok())
        .context("the image child takes its limits")?;
    limit_resources(&limits)?;
    let mut source = Vec::new();
    io::stdin()
        .lock()
        .take(limits.largest_source)
        .read_to_end(&mut source)?;
    let converted = match (kind, rendition.to_str()) {
        (PreviewFileKind::Image, Some("display")) => image::display(&source, &limits),
        (PreviewFileKind::Image, Some("still")) => image::still(&source, &limits),
        (PreviewFileKind::Svg, Some("display")) => svg::display(&source, &limits.work),
        (PreviewFileKind::Svg, Some("still")) => svg::still(&source, &limits.work),
        (
            PreviewFileKind::Code
            | PreviewFileKind::Json
            | PreviewFileKind::Markdown
            | PreviewFileKind::PlainText,
            Some("still"),
        ) => text_still::still(&source, kind, &limits.work),
        _ => Err(anyhow!("no image converter for this job")),
    }?;
    answer(converted)
}

/// Writes `null` when no size of the rendition fits its bound.
fn answer(converted: Option<Rendition>) -> Result<()> {
    let head = converted.as_ref().map(|rendition| Head {
        size: rendition.bytes.len(),
        parts: rendition.parts,
        facts: rendition.facts.clone(),
    });
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, &head)?;
    stdout.write_all(b"\n")?;
    if let Some(rendition) = converted {
        stdout.write_all(&rendition.bytes)?;
    }
    stdout.flush()?;
    Ok(())
}

/// Lowers only the current limits, never past a hard limit a container set lower: raising one is refused.
fn limit_resources(set: &ChildLimits) -> Result<()> {
    let limits = [
        // Counts what the process writes, not its executable or reserved addresses; macOS doesn't apply it to `mmap`.
        (Resource::Data, set.memory),
        // `Data` leaves the stack out, and a container can start with an unlimited one.
        (Resource::Stack, set.work.stack),
        (Resource::Cpu, set.cpu_seconds),
        // A crash must not copy the file's content out of the sealed storage into a core dump.
        (Resource::Core, 0),
    ];
    for (resource, limit) in limits {
        let Rlimit { maximum, .. } = getrlimit(resource);
        let current = Some(maximum.map_or(limit, |hard| hard.min(limit)));
        setrlimit(resource, Rlimit { current, maximum })?;
    }
    Ok(())
}

fn program() -> io::Result<PathBuf> {
    // An upgrade that replaces the file leaves `current_exe` naming a deleted path; the link still starts this version.
    if cfg!(target_os = "linux") {
        Ok(PathBuf::from("/proc/self/exe"))
    } else {
        env::current_exe()
    }
}

/// Copies the version's bytes into the child, which reads them all before it answers.
async fn send(
    mut source: ByteStream<'static>,
    mut stdin: ChildStdin,
) -> Result<(), AttemptFailure> {
    while let Some(chunk) = source.next().await {
        match stdin.write_all(&chunk?).await {
            // The child ended early, and its exit status says why.
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => break,
            written => written.map_err(failed)?,
        }
    }
    Ok(())
}

/// `None` when no size of the rendition fits its bound.
async fn read_head(stdout: &mut BufReader<ChildStdout>) -> Result<Option<Head>, AttemptFailure> {
    let mut line = Vec::new();
    stdout
        .take(HEAD_LIMIT)
        .read_until(b'\n', &mut line)
        .await
        .map_err(failed)?;
    serde_json::from_slice(&line).map_err(failed)
}

/// The child's output, failing at its end unless the child exited cleanly; dropping it kills the child.
fn output(stdout: BufReader<ChildStdout>, child: Child) -> ByteStream<'static> {
    stream::try_unfold((stdout, child), |(mut stdout, child)| async move {
        let mut chunk = BytesMut::with_capacity(OUTPUT_CHUNK);
        let read = stdout.read_buf(&mut chunk).await;
        if read.map_err(anyhow::Error::from)? == 0 {
            exited(child).await?;
            return Ok::<_, StorageError>(None);
        }
        Ok(Some((chunk.freeze(), (stdout, child))))
    })
    .boxed()
}

async fn exited(mut child: Child) -> Result<()> {
    let status = child.wait().await?;
    ensure!(status.success(), "the image child ended with {status}");
    Ok(())
}

fn failed(error: impl Into<anyhow::Error>) -> AttemptFailure {
    AttemptFailure::Failed(error.into())
}
