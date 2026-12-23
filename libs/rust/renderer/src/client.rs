use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use bytes::Bytes;
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use futures_util::stream::{self, BoxStream, StreamExt};
use http::HeaderMap;
use http::header::TE;
use http_body_util::BodyExt;
use reqwest::redirect::Policy;
use reqwest::{Body, Client, Error as ReqwestError, Response, StatusCode};
use serde::Deserialize;
use tokio::sync::oneshot;
use typed_builder::TypedBuilder;
use url::Url;

use crate::wire::{
    FACTS_TRAILER, JOB_TIMEOUT, JsonObject, REASON_FAILED, RENDER_BUSY_CODE,
    RENDER_SOURCE_FAILED_CODE, RENDER_UNAVAILABLE_CODE, RENDER_UNRENDERABLE_CODE, RENDERS_PATH,
};
use crate::{
    Facts, PreviewKind, PreviewRenderer, PreviewRendererCapabilities, RenderError, RenderRequest,
    RenderStream, RenditionKind,
};

/// Calls a renderer sidecar over HTTP. An extract's answer ends with no facts trailer, so its facts resolve empty.
#[derive(Clone, Debug)]
pub struct RendererClient {
    http: Client,
    base: Url,
    kinds: Vec<PreviewKind>,
}

impl RendererClient {
    /// `kinds` are the renderer kinds that sidecar's image offers.
    pub fn new(base: Url, kinds: Vec<PreviewKind>) -> Result<Self, RenderError> {
        let http = Client::builder()
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(JOB_TIMEOUT)
            .build()?;
        Ok(Self { http, base, kinds })
    }

    async fn call(&self, request: &RenderRequest) -> Result<RenderStream, RenderError> {
        let mut endpoint = self.base.clone();
        let path = format!("{}{RENDERS_PATH}", endpoint.path().trim_end_matches('/'));
        endpoint.set_path(&path);
        endpoint.set_query(None);
        endpoint.set_fragment(None);
        let response = self
            .http
            .post(endpoint)
            // HTTP/1.1 servers send trailers only to a caller that asks for them.
            .header(TE, "trailers")
            .json(request)
            .send()
            .await
            .map_err(ReqwestError::without_url)?;
        if response.status() != StatusCode::OK {
            return Err(problem_error(response).await);
        }
        let (sender, facts) = oneshot::channel();
        let body = http::Response::<Body>::from(response).into_body();
        let trailer_required = request.rendition_kind != RenditionKind::Extract;
        Ok(RenderStream {
            bytes: response_bytes(body, sender, trailer_required),
            facts,
        })
    }
}

impl PreviewRenderer for RendererClient {
    fn capabilities(&self) -> PreviewRendererCapabilities {
        PreviewRendererCapabilities {
            kinds: self.kinds(),
        }
    }

    fn kinds(&self) -> Vec<PreviewKind> {
        self.kinds.clone()
    }

    fn render<'a>(
        &'a self,
        request: &'a RenderRequest,
    ) -> BoxFuture<'a, Result<RenderStream, RenderError>> {
        if self.kinds.contains(&request.kind) {
            self.call(request).boxed()
        } else {
            ready(Err(RenderError::UnsupportedKind)).boxed()
        }
    }
}

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Refusal {
    code: String,
    #[builder(default = None)]
    reason: Option<String>,
}

struct ResponseBody {
    body: Body,
    sender: oneshot::Sender<Facts>,
    facts: Option<Facts>,
    /// Whether the body must end with the facts trailer to be complete.
    trailer_required: bool,
}

impl ResponseBody {
    async fn next(&mut self) -> Result<Option<Bytes>, RenderError> {
        while let Some(frame) = self.body.frame().await {
            if self.facts.is_some() {
                return Err(incomplete());
            }
            let frame = frame.map_err(|_| incomplete())?;
            match frame.into_data() {
                Ok(data) => return Ok(Some(data)),
                Err(frame) => {
                    let headers = frame.into_trailers().map_err(|_| incomplete())?;
                    self.facts = Some(decode_facts(&headers).ok_or_else(incomplete)?);
                }
            }
        }
        Ok(None)
    }
}

fn response_bytes(
    body: Body,
    sender: oneshot::Sender<Facts>,
    trailer_required: bool,
) -> BoxStream<'static, Result<Bytes, RenderError>> {
    let state = ResponseBody {
        body,
        sender,
        facts: None,
        trailer_required,
    };
    stream::unfold(Some(state), |state| async move {
        let mut state = state?;
        match state.next().await {
            Ok(Some(data)) => Some((Ok(data), Some(state))),
            Ok(None) => match state
                .facts
                .or_else(|| (!state.trailer_required).then(Facts::default))
            {
                Some(facts) => {
                    let _closed = state.sender.send(facts);
                    None
                }
                None => Some((Err(incomplete()), None)),
            },
            Err(error) => Some((Err(error), None)),
        }
    })
    .boxed()
}

fn decode_facts(headers: &HeaderMap) -> Option<Facts> {
    let mut values = headers.get_all(FACTS_TRAILER).iter();
    let value = values.next()?;
    if values.next().is_some() {
        return None;
    }
    let bytes = URL_SAFE_NO_PAD.decode(value.as_bytes()).ok()?;
    serde_json::from_slice::<JsonObject<Facts>>(&bytes)
        .ok()
        .map(|object| object.0)
}

fn incomplete() -> RenderError {
    RenderError::Unrenderable {
        reason: REASON_FAILED.into(),
    }
}

async fn problem_error(response: Response) -> RenderError {
    let status = response.status();
    // A proxy answers for a renderer that is out with either, often with a body of its own.
    let down = matches!(
        status,
        StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE
    );
    let unavailable = || RenderError::Refused {
        code: RENDER_UNAVAILABLE_CODE.into(),
    };
    let refusal: Refusal = match response.json().await {
        Ok(JsonObject(refusal)) => refusal,
        Err(_) if down => return unavailable(),
        Err(error) => return error.without_url().into(),
    };
    match (status, refusal.code.as_str()) {
        (StatusCode::SERVICE_UNAVAILABLE, RENDER_BUSY_CODE) => RenderError::Busy,
        (StatusCode::BAD_GATEWAY, RENDER_SOURCE_FAILED_CODE) => RenderError::SourceFailed,
        (StatusCode::UNPROCESSABLE_ENTITY, RENDER_UNRENDERABLE_CODE) => RenderError::Unrenderable {
            reason: refusal.reason.unwrap_or_else(|| REASON_FAILED.into()),
        },
        _ if down => unavailable(),
        _ => RenderError::Refused { code: refusal.code },
    }
}
