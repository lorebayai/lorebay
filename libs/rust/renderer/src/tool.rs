use std::ffi::OsStr;
use std::fs::{File, write};
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use typed_builder::TypedBuilder;

use crate::convert::{ConvertError, failed};
use crate::job::MAX_EXTENSION_CHARS;

pub(crate) const SCRATCH: &str = "/scratch";
// Fixed: it leaves a conversion's last steps their time within its 45 seconds.
pub(crate) const TOOL_LIMIT: Duration = Duration::from_secs(40);

/// An external program run by absolute path, with stdin null.
pub(crate) struct Tool {
    command: Command,
    stderr_path: PathBuf,
    program: &'static str,
}

/// How a tool ended: whether it exited with success, its exit code unless a signal ended it, the signal that did,
/// and the end of its stderr.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ToolExit {
    pub(crate) success: bool,
    pub(crate) code: Option<i32>,
    pub(crate) signal: Option<i32>,
    pub(crate) stderr: String,
}

impl Tool {
    pub(crate) fn new(program: &'static str) -> Self {
        let name = Path::new(program)
            .file_name()
            .and_then(OsStr::to_str)
            .unwrap_or("tool");
        let mut command = Command::new(program);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        Self {
            command,
            stderr_path: Path::new(SCRATCH).join(format!("{name}.stderr")),
            program,
        }
    }

    pub(crate) fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.command.args(args);
        self
    }

    pub(crate) fn env(mut self, key: &str, value: &str) -> Self {
        self.command.env(key, value);
        self
    }

    pub(crate) fn stdout_to(mut self, path: &Path) -> Result<Self, ConvertError> {
        self.command.stdout(File::create(path).map_err(failed)?);
        Ok(self)
    }

    /// Kills the program past `limit` and answers `ConvertError::TimedOut`; looks at each `poll` whether it ended.
    pub(crate) fn run(mut self, limit: Duration, poll: Duration) -> Result<ToolExit, ConvertError> {
        let stderr = File::create(&self.stderr_path).map_err(failed)?;
        let mut child = self
            .command
            .stderr(stderr)
            .spawn()
            .map_err(|error| failed(format!("{} did not start: {error}", self.program)))?;
        let started = Instant::now();
        let status = loop {
            if let Some(status) = child.try_wait().map_err(failed)? {
                break status;
            }
            if started.elapsed() >= limit {
                // The kill's own errors are moot: the job fails either way.
                drop(child.kill());
                drop(child.wait());
                return Err(ConvertError::TimedOut(format!(
                    "{} passed its {}-second limit",
                    self.program,
                    limit.as_secs()
                )));
            }
            sleep(poll);
        };
        Ok(ToolExit::builder()
            .success(status.success())
            .code(status.code())
            .signal(status.signal())
            .stderr(stderr_tail(&self.stderr_path)?)
            .build())
    }
}

impl ToolExit {
    /// How the tool ended: the code it exited with, or the signal that ended it.
    pub(crate) fn ending(&self) -> String {
        match (self.code, self.signal) {
            (Some(code), _) => format!("exited with code {code}"),
            (None, Some(signal)) => format!("was ended by signal {signal}"),
            (None, None) => "ended with neither an exit code nor a signal".to_owned(),
        }
    }

    /// A failure saying `message`, then the end of the tool's stderr when it wrote any.
    pub(crate) fn failed(&self, message: &str) -> ConvertError {
        let stderr = self.stderr.trim();
        if stderr.is_empty() {
            failed(message)
        } else {
            failed(format!("{message}: {stderr}"))
        }
    }
}

/// Writes the job's source into scratch; the extension joins the name only when it is 1 to 32 ASCII letters and digits.
pub(crate) fn write_source(
    source: &[u8],
    extension: Option<&str>,
) -> Result<PathBuf, ConvertError> {
    let name = match extension.filter(|extension| plain_extension(extension)) {
        Some(extension) => format!("source.{extension}"),
        None => "source".to_owned(),
    };
    let path = Path::new(SCRATCH).join(name);
    write(&path, source).map_err(failed)?;
    Ok(path)
}

/// Reads a file whole, holding at most `limit + 1` bytes; fails when it is missing or longer than `limit` bytes.
pub(crate) fn read_capped(path: &Path, limit: u64) -> Result<Vec<u8>, ConvertError> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|error| failed(format!("{}: {error}", path.display())))?
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(failed)?;
    if u64::try_from(bytes.len()).map_err(failed)? > limit {
        return Err(failed(format!(
            "{} passes its limit of {limit} bytes",
            path.display()
        )));
    }
    Ok(bytes)
}

const STDERR_TAIL: u64 = 4096;

fn plain_extension(extension: &str) -> bool {
    (1..=MAX_EXTENSION_CHARS).contains(&extension.len())
        && extension.chars().all(|c| c.is_ascii_alphanumeric())
}

fn stderr_tail(path: &Path) -> Result<String, ConvertError> {
    let mut file = File::open(path).map_err(failed)?;
    let length = file.metadata().map_err(failed)?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(STDERR_TAIL)))
        .map_err(failed)?;
    let mut tail = Vec::new();
    file.take(STDERR_TAIL)
        .read_to_end(&mut tail)
        .map_err(failed)?;
    Ok(String::from_utf8_lossy(&tail).into_owned())
}
