use std::io::{self, BufRead, Read, Write};
use std::process::{ExitCode, exit};
use std::thread::{sleep, spawn};
use std::time::Instant;

use crate::convert::{ConvertError, convert as convert_job, failed};
use crate::job::{
    CONVERT_BUDGET, EXIT_PASSWORD_PROTECTED, EXIT_TEXT_CHANGED, RenditionHead, SandboxJob,
    source_limit,
};
use crate::wire::JsonObject;

/// The sandbox's program: writes its rendition only once the whole of it exists.
/// Ends the process with code 1 after 45 seconds.
pub fn convert() -> ExitCode {
    let started = Instant::now();
    // A stuck converter fails its job here, before the sidecar's 50-second kill; as PID 1 its exit ends every child.
    spawn(|| {
        sleep(CONVERT_BUDGET);
        exit(1);
    });
    match answer(started) {
        Ok(()) => ExitCode::SUCCESS,
        Err(ConvertError::PasswordProtected) => ExitCode::from(EXIT_PASSWORD_PROTECTED),
        Err(ConvertError::TextChanged) => ExitCode::from(EXIT_TEXT_CHANGED),
        Err(ConvertError::Failed(_) | ConvertError::TimedOut(_)) => ExitCode::FAILURE,
    }
}

fn answer(started: Instant) -> Result<(), ConvertError> {
    let mut input = io::stdin().lock();
    let mut line = Vec::new();
    input
        .by_ref()
        .take(JOB_LINE_LIMIT)
        .read_until(b'\n', &mut line)
        .map_err(failed)?;
    if !line.ends_with(b"\n") {
        return Err(failed("the sandbox job line is missing or too long"));
    }
    let JsonObject(job): JsonObject<SandboxJob> = serde_json::from_slice(&line).map_err(failed)?;
    if job.size > source_limit(job.rendition_kind) {
        return Err(failed("the source exceeds the rendition size limit"));
    }
    let mut source = vec![0; usize::try_from(job.size).map_err(failed)?];
    input.read_exact(&mut source).map_err(failed)?;

    let converted = convert_job(&job, &source, started)?;
    let head = RenditionHead::builder()
        .length(u64::try_from(converted.pack.len()).map_err(failed)?)
        .facts(converted.facts)
        .build();
    let mut line = serde_json::to_vec(&head).map_err(failed)?;
    line.push(b'\n');

    let mut output = io::stdout().lock();
    output.write_all(&line).map_err(failed)?;
    output.write_all(&converted.pack).map_err(failed)?;
    output.flush().map_err(failed)
}

const JOB_LINE_LIMIT: u64 = 1 << 20;
