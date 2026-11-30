use std::path::PathBuf;
use std::process::Stdio;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};
use typed_builder::TypedBuilder;

use super::worker_events::WorkerEvent;

#[derive(Clone, Debug)]
pub enum TraceMode {
    Count,
    SlowMetadata,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TraceSpec {
    pub config: PathBuf,
    pub trace: PathBuf,
    pub mode: TraceMode,
}

pub async fn serve(
    spec: TraceSpec,
    aborted: oneshot::Receiver<()>,
    stopped: oneshot::Receiver<()>,
    events: mpsc::UnboundedSender<WorkerEvent>,
) -> Result<()> {
    let mut child = spawn(spec)?;
    let stderr = child.stderr.take().context("server stderr was not piped")?;
    let logs = tokio::spawn(async move {
        let mut lines = BufReader::new(stderr).lines();
        while let Some(line) = lines.next_line().await? {
            if let Ok(value) = serde_json::from_str::<Value>(&line)
                && value["target"]
                    .as_str()
                    .is_some_and(|target| target.starts_with("lorebayd::worker::"))
                && let Some(fields) = value["fields"].as_object()
            {
                let event = fields
                    .iter()
                    .map(|(key, value)| {
                        (
                            key.clone(),
                            value
                                .as_str()
                                .map_or_else(|| value.to_string(), str::to_owned),
                        )
                    })
                    .collect();
                let _ = events.send(event);
            }
        }
        Ok::<_, anyhow::Error>(())
    });
    tokio::select! {
        _ = aborted => { child.kill().await?; }
        _ = stopped => {
            let pid = child.id().context("server has no process ID")?;
            let status = Command::new("kill").args(["-TERM", &pid.to_string()]).status().await?;
            anyhow::ensure!(status.success(), "server signal failed");
            anyhow::ensure!(child.wait().await?.success(), "server shutdown failed");
        }
        status = child.wait() => { anyhow::ensure!(status?.success(), "traced server exited early"); }
    }
    logs.await??;
    Ok(())
}

fn spawn(spec: TraceSpec) -> Result<Child> {
    let mut command = Command::new("strace");
    if matches!(spec.mode, TraceMode::SlowMetadata) {
        command.args(["-e", "inject=statx:delay_enter=250ms"]);
    }
    command
        .args([
            "-D",
            "-f",
            "-yy",
            "-e",
            "trace=statx,newfstatat,getdents64,lseek",
            "-o",
        ])
        .arg(spec.trace)
        .arg(env!("CARGO_BIN_EXE_lorebayd"))
        .arg("--config")
        .arg(spec.config)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .context("strace is required for the local-listing work scenario")
}
