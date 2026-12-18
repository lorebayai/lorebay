use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{Instant, timeout};
use url::Url;
use uuid::Uuid;

/// One Mailgun message request captured by [`MailStub`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecordedMail {
    pub authorization: Option<String>,
    pub domain: String,
    pub fields: BTreeMap<String, String>,
    pub from: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub html: Option<String>,
    pub subject: Option<String>,
    pub text: Option<String>,
    pub to: Option<String>,
}

/// Loopback Mailgun HTTP stub that records `POST /v3/{domain}/messages` requests.
#[derive(Clone, Debug)]
pub struct MailStub {
    address: SocketAddr,
    notify: Arc<Notify>,
    recorded: Arc<Mutex<Vec<RecordedMail>>>,
    responses: Arc<Mutex<VecDeque<(StatusCode, Value)>>>,
    _server: Arc<ServerTask>,
}

impl MailStub {
    /// Starts the loopback stub on an ephemeral `127.0.0.1` port.
    pub async fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("bind mail stub")?;
        let address = listener.local_addr().context("mail stub address")?;
        let state = StubState {
            notify: Arc::new(Notify::new()),
            recorded: Arc::new(Mutex::new(Vec::new())),
            responses: Arc::new(Mutex::new(VecDeque::new())),
        };
        let app = Router::new()
            .route("/v3/{domain}/messages", post(handle_post))
            .with_state(state.clone());
        let handle = tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });
        Ok(Self {
            address,
            notify: state.notify,
            recorded: state.recorded,
            responses: state.responses,
            _server: Arc::new(ServerTask(handle)),
        })
    }

    /// Base URL passed to `notifier.mailgun_api_url`.
    pub fn base_url(&self) -> Result<Url> {
        Url::parse(&format!("http://{}", self.address)).context("invalid Mailgun stub URL")
    }

    /// All requests received so far, oldest first.
    pub fn messages(&self) -> Vec<RecordedMail> {
        lock(&self.recorded).clone()
    }

    /// Queues one custom HTTP response for the next `POST` (defaults to `200 OK` JSON).
    pub fn queue_response(&self, status: StatusCode, body: Value) {
        lock(&self.responses).push_back((status, body));
    }

    /// Waits until at least `count` requests arrive or `budget` elapses.
    pub async fn wait_for_messages(
        &self,
        count: usize,
        budget: Duration,
    ) -> Result<Vec<RecordedMail>> {
        let deadline = Instant::now() + budget;
        loop {
            let current = self.messages();
            if current.len() >= count {
                return Ok(current);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(anyhow!(
                    "timed out waiting for {count} emails; received {}",
                    current.len()
                ));
            }
            let _ = timeout(remaining, self.notify.notified()).await;
        }
    }
}

#[derive(Clone)]
struct StubState {
    notify: Arc<Notify>,
    recorded: Arc<Mutex<Vec<RecordedMail>>>,
    responses: Arc<Mutex<VecDeque<(StatusCode, Value)>>>,
}

#[derive(Debug)]
struct ServerTask(JoinHandle<()>);

impl Drop for ServerTask {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn handle_post(
    State(state): State<StubState>,
    Path(domain): Path<String>,
    req_headers: HeaderMap,
    body: Bytes,
) -> (StatusCode, Json<Value>) {
    let mut headers = BTreeMap::new();
    for (name, val) in &req_headers {
        if let Ok(t) = val.to_str() {
            headers.insert(name.as_str().to_owned(), t.to_owned());
        }
    }
    let authorization = headers.get(header::AUTHORIZATION.as_str()).cloned();
    let ct = req_headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    let fields = ct.map(|c| parse_multipart(c, &body)).unwrap_or_default();
    let entry = RecordedMail {
        authorization,
        domain,
        from: fields.get("from").cloned(),
        headers,
        html: fields.get("html").cloned(),
        subject: fields.get("subject").cloned(),
        text: fields.get("text").cloned(),
        to: fields.get("to").cloned(),
        fields,
    };
    lock(&state.recorded).push(entry);
    state.notify.notify_waiters();
    match lock(&state.responses).pop_front() {
        Some((status, body)) => (status, Json(body)),
        None => (
            StatusCode::OK,
            Json(
                json!({ "id": format!("<{}@mail-stub.local>", Uuid::now_v7()), "message": "Queued. Thank you." }),
            ),
        ),
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn parse_multipart(content_type: &str, body: &[u8]) -> BTreeMap<String, String> {
    let mut fields = BTreeMap::new();
    let Some(boundary) = header_param(content_type, "boundary") else {
        return fields;
    };
    let text = String::from_utf8_lossy(body);
    let marker = format!("--{boundary}");
    for part in text.split(&marker) {
        let Some(content) = part
            .strip_prefix("\r\n")
            .or_else(|| part.strip_prefix('\n'))
        else {
            continue;
        };
        if content.starts_with("--") {
            continue;
        }
        let Some((raw_headers, raw_val)) = content
            .split_once("\r\n\r\n")
            .or_else(|| content.split_once("\n\n"))
        else {
            continue;
        };
        let Some(name) = raw_headers.lines().find_map(|line| {
            let (k, rest) = line.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-disposition")
                .then(|| header_param(rest, "name"))
                .flatten()
        }) else {
            continue;
        };
        let val = raw_val
            .strip_suffix("\r\n")
            .or_else(|| raw_val.strip_suffix('\n'))
            .unwrap_or(raw_val);
        fields.insert(name.to_owned(), val.to_owned());
    }
    fields
}

fn header_param<'a>(header: &'a str, key: &str) -> Option<&'a str> {
    header.split(';').find_map(|seg| {
        let (k, v) = seg.trim().split_once('=')?;
        k.trim()
            .eq_ignore_ascii_case(key)
            .then(|| v.trim().trim_matches('"'))
    })
}
