use std::net::TcpListener as BoundListener;
use std::path::Path;
use std::process::Stdio;
use std::thread::{self, JoinHandle};
use std::time::Duration;
use tokio::process::Command;

use super::worker_events::{WorkerEvent, WorkerEvents};
use anyhow::Result;
use lorebayd::{Config, run};
use tokio::net::TcpListener;
use tokio::runtime::Builder;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep, timeout};
use tracing::subscriber::with_default;

use super::POLL_INTERVAL;

pub struct ServerTask {
    abort: Option<oneshot::Sender<()>>,
    shutdown: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<Result<()>>>,
    logs: Option<mpsc::UnboundedReceiver<WorkerEvent>>,
}

impl ServerTask {
    pub fn start(config: Config, listener: BoundListener) -> Self {
        listener.set_nonblocking(true).unwrap();
        let (shutdown, stopped) = oneshot::channel();
        let (abort, aborted) = oneshot::channel();
        let (events, logs) = mpsc::unbounded_channel();
        let thread = thread::spawn(move || serve(config, listener, stopped, aborted, events));
        Self {
            abort: Some(abort),
            shutdown: Some(shutdown),
            thread: Some(thread),
            logs: Some(logs),
        }
    }

    pub fn executable(config: &Path, umask: Option<u32>) -> Self {
        let config = config.to_owned();
        let (shutdown, stopped) = oneshot::channel();
        let (abort, aborted) = oneshot::channel();
        let thread = thread::spawn(move || {
            Builder::new_current_thread().enable_all().build()?.block_on(async {
                let mut command = Command::new(env!("CARGO_BIN_EXE_lorebayd"));
                if let Some(umask) = umask {
                    command = Command::new("/bin/sh");
                    command.args(["-c", "umask \"$2\"; exec \"$0\" --config \"$1\""])
                        .arg(env!("CARGO_BIN_EXE_lorebayd")).arg(&config).arg(format!("{umask:03o}"));
                } else {
                    command.arg("--config").arg(&config);
                }
                let mut child = command
                    .stdout(Stdio::null()).stderr(Stdio::null())
                    .kill_on_drop(true).spawn()?;
                tokio::select! {
                    _ = aborted => { child.kill().await?; }
                    _ = stopped => {
                        let pid = child.id().ok_or_else(|| anyhow::anyhow!("Server has no process ID"))?;
                        let status = Command::new("kill").args(["-TERM", &pid.to_string()]).status().await?;
                        anyhow::ensure!(status.success(), "Server signal failed");
                        anyhow::ensure!(child.wait().await?.success(), "Server shutdown failed");
                    }
                    status = child.wait() => { anyhow::ensure!(status?.success(), "Server exited early"); }
                }
                Ok(())
            })
        });
        Self {
            abort: Some(abort),
            shutdown: Some(shutdown),
            thread: Some(thread),
            logs: None,
        }
    }

    pub async fn wait_for_worker_event(&mut self, message: &str) -> WorkerEvent {
        timeout(super::TEST_TIMEOUT, async {
            loop {
                let event = self
                    .logs
                    .as_mut()
                    .unwrap()
                    .recv()
                    .await
                    .expect("server log stream closed");
                if event.get("message").is_some_and(|value| value == message) {
                    return event;
                }
            }
        })
        .await
        .expect("expected worker event before the deadline")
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

fn serve(
    config: Config,
    listener: BoundListener,
    stopped: oneshot::Receiver<()>,
    aborted: oneshot::Receiver<()>,
    events: mpsc::UnboundedSender<WorkerEvent>,
) -> Result<()> {
    let runtime = Builder::new_current_thread().enable_all().build()?;
    with_default(WorkerEvents(events), || {
        runtime.block_on(async {
            let listener = TcpListener::from_std(listener)?;
            tokio::select! {
                biased;
                _ = aborted => Ok(()),
                result = run(config, listener, async { let _ = stopped.await; }) => result,
            }
        })
    })
}
