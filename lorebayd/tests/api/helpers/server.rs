use std::collections::VecDeque;
use std::net::{SocketAddr, TcpListener as BoundListener};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, BufReader, Lines, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, ChildStderr, Command};
use tokio::runtime::Builder;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::{Instant, sleep, timeout};

use super::worker_events::{WorkerEvent, record_worker_event};
use super::{POLL_INTERVAL, STARTUP_TIMEOUT};

pub struct ServerTask {
    abort: Option<oneshot::Sender<()>>,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<Result<()>>>,
    logs: mpsc::UnboundedReceiver<WorkerEvent>,
    buffered: VecDeque<WorkerEvent>,
}

struct Control {
    abort: oneshot::Receiver<()>,
    shutdown: oneshot::Receiver<()>,
    started: oneshot::Sender<SocketAddr>,
    events: mpsc::UnboundedSender<WorkerEvent>,
}

impl ServerTask {
    pub async fn executable(
        config: &Path,
        listener: BoundListener,
        umask: Option<u32>,
    ) -> (Self, SocketAddr) {
        let config = config.to_owned();
        let (shutdown, stopped) = oneshot::channel();
        let (abort, aborted) = oneshot::channel();
        let (started, listening) = oneshot::channel();
        let (events, logs) = mpsc::unbounded_channel();
        let control = Control {
            abort: aborted,
            shutdown: stopped,
            started,
            events,
        };
        let thread = thread::spawn(move || {
            Builder::new_current_thread()
                .enable_all()
                .build()?
                .block_on(serve(config, listener, umask, control))
        });
        let mut task = Self {
            abort: Some(abort),
            shutdown: Some(shutdown),
            thread: Some(thread),
            logs,
            buffered: VecDeque::new(),
        };
        let address = timeout(STARTUP_TIMEOUT, listening)
            .await
            .unwrap()
            .unwrap_or_else(|_| {
                let result = task.join();
                panic!("Server exited before startup: {result:?}");
            });
        (task, address)
    }

    pub async fn wait_for_worker_event(&mut self, message: &str) -> WorkerEvent {
        timeout(
            super::TEST_TIMEOUT,
            self.take_worker_event(|event| {
                event.get("message").is_some_and(|value| value == message)
            }),
        )
        .await
        .expect("expected worker event before the deadline")
    }

    pub async fn finish_worker_round(&mut self, started: &str, finished: &str) -> WorkerEvent {
        let event = timeout(
            super::STARTUP_TIMEOUT,
            self.take_worker_event(|event| {
                event
                    .get("message")
                    .is_some_and(|value| value == started || value == finished)
            }),
        )
        .await
        .expect("worker round did not finish");
        assert_eq!(
            event["message"], finished,
            "a second interval started before all work finished"
        );
        event
    }

    pub fn assert_running(&mut self) {
        if self.thread.as_ref().unwrap().is_finished() {
            let result = self.join();
            panic!("server exited before the expected response: {result:?}");
        }
    }

    pub fn begin_shutdown(&mut self) {
        self.assert_running();
        self.shutdown.take().unwrap().send(()).unwrap();
    }

    pub async fn finish_shutdown(&mut self, budget: Duration) {
        self.wait_for_exit(budget).await.unwrap();
    }

    pub async fn wait_for_exit(&mut self, budget: Duration) -> Result<()> {
        let deadline = Instant::now() + budget;
        while !self.thread.as_ref().unwrap().is_finished() {
            if Instant::now() >= deadline {
                self.fail("server did not exit before the deadline");
            }
            sleep(POLL_INTERVAL).await;
        }
        self.join()
    }

    pub fn fail(&mut self, message: &str) -> ! {
        self.assert_running();
        panic!("{message}");
    }

    fn join(&mut self) -> Result<()> {
        self.thread.take().unwrap().join().unwrap()
    }

    async fn take_worker_event(&mut self, matches: impl Fn(&WorkerEvent) -> bool) -> WorkerEvent {
        if let Some(position) = self.buffered.iter().position(&matches) {
            return self.buffered.remove(position).unwrap();
        }
        loop {
            let event = self.logs.recv().await.expect("server log stream closed");
            if matches(&event) {
                return event;
            }
            self.buffered.push_back(event);
        }
    }
}

impl Drop for ServerTask {
    fn drop(&mut self) {
        if let Some(abort) = self.abort.take() {
            let _ = abort.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

async fn serve(
    config: PathBuf,
    listener: BoundListener,
    umask: Option<u32>,
    control: Control,
) -> Result<()> {
    let mut child = command(&config, umask)
        .env_clear()
        .env("TOKIO_WORKER_THREADS", "2")
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    let mut lines =
        BufReader::new(child.stderr.take().context("Server stderr is missing")?).lines();
    let address = timeout(STARTUP_TIMEOUT, read_address(&mut lines, &control.events)).await??;
    let _ = control.started.send(address);
    let drain = async move {
        while let Ok(Some(line)) = lines.next_line().await {
            record_worker_event(&line, &control.events);
        }
    };
    let _logs = tokio::spawn(drain);
    // Readiness must accept new connections while the child drains in-flight requests.
    let mut forwarding = tokio::spawn(forward(listener, address));
    tokio::select! {
        _ = control.abort => { child.kill().await?; }
        _ = control.shutdown => { stop(&mut child).await?; }
        status = child.wait() => { anyhow::ensure!(status?.success(), "Server exited early"); }
        result = &mut forwarding => { result??; }
    }
    forwarding.abort();
    let _ = forwarding.await;
    Ok(())
}

fn command(config: &Path, umask: Option<u32>) -> Command {
    if let Some(umask) = umask {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "umask \"$2\"; exec \"$0\" --config \"$1\""])
            .arg(env!("CARGO_BIN_EXE_lorebayd"))
            .arg(config)
            .arg(format!("{umask:03o}"));
        command
    } else {
        let mut command = Command::new(env!("CARGO_BIN_EXE_lorebayd"));
        command.arg("--config").arg(config);
        command
    }
}

async fn read_address(
    lines: &mut Lines<BufReader<ChildStderr>>,
    events: &mpsc::UnboundedSender<WorkerEvent>,
) -> Result<SocketAddr> {
    let mut startup_logs = Vec::new();
    while let Some(line) = lines.next_line().await? {
        if !record_worker_event(&line, events) {
            startup_logs.push(line.clone());
        }
        if let Ok(entry) = serde_json::from_str::<Value>(&line)
            && let Some(address) = entry["fields"]["listen_address"].as_str()
        {
            return Ok(address.parse()?);
        }
    }
    anyhow::bail!(
        "Server stopped before logging listen_address:\n{}",
        startup_logs.join("\n")
    )
}

async fn stop(child: &mut Child) -> Result<()> {
    let pid = child.id().context("Server has no process ID")?;
    let status = Command::new("kill")
        .args(["-TERM", &pid.to_string()])
        .status()
        .await?;
    anyhow::ensure!(status.success(), "Server signal failed");
    anyhow::ensure!(child.wait().await?.success(), "Server shutdown failed");
    Ok(())
}

async fn forward(listener: BoundListener, address: SocketAddr) -> Result<()> {
    listener.set_nonblocking(true)?;
    let listener = TcpListener::from_std(listener)?;
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            accepted = listener.accept() => {
                let (mut client, _) = accepted?;
                connections.spawn(async move {
                    if let Ok(mut server) = TcpStream::connect(address).await {
                        let _ = copy_bidirectional(&mut client, &mut server).await;
                    }
                });
            }
            Some(_) = connections.join_next() => {}
        }
    }
}
