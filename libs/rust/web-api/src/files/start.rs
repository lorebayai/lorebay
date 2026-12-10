use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileCompleted, AgentFileName, AgentFileRole, AgentFileStore, AgentFileSummary, FileAt,
    INLINE_STORE_LIMIT, NewAgentFile, NewAgentFileStore, StorePart, StoreReport, TaskTarget,
    put_agent_file_part, report_agent_file, start_agent_file_store,
};
use lorebay_http::{ApiTime, feature_unsupported};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::INLINE_START_BODY;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::problems::ApiProblem;
use crate::tasks::TaskPath;
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(super) struct StartRequest {
    name: String,
    size: u64,
    #[serde(default)]
    role: AgentFileRole,
    description: String,
    text: Option<String>,
    #[serde(default)]
    capture: bool,
    content: Option<String>,
    encoding: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileRef {
    id: String,
    key: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoreAnswer {
    outcome: &'static str,
    id: String,
    file: FileRef,
    version: u64,
    declared_size: u64,
    received: u64,
    upload: String,
    state: &'static str,
    expires_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct FileAnswer {
    outcome: &'static str,
    id: String,
    key: String,
    name: String,
    description: String,
    role: AgentFileRole,
    text: Option<String>,
    size: i64,
    scanned: bool,
    created_at: ApiTime,
    completed_at: ApiTime,
    task_title: String,
}

impl TryFrom<AgentFileStore> for StoreAnswer {
    type Error = ApiProblem;

    fn try_from(store: AgentFileStore) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: "done",
            file: FileRef {
                id: store.id.clone(),
                key: store.key,
            },
            id: store.id,
            version: 1,
            declared_size: store.declared_size,
            received: store.received,
            upload: store.upload,
            state: "open",
            expires_at: api_time(store.expires_at)?,
        })
    }
}

impl TryFrom<AgentFileCompleted> for FileAnswer {
    type Error = ApiProblem;

    fn try_from(completed: AgentFileCompleted) -> Result<Self, Self::Error> {
        let file = completed.agent_file;
        Ok(Self {
            outcome: "done",
            id: file.id,
            key: file.key,
            name: file.file_name,
            description: file.summary,
            role: file.role,
            text: file.text,
            size: file.size,
            scanned: file.scanned,
            created_at: api_time(file.created_at)?,
            completed_at: api_time(file.completed_at)?,
            task_title: completed.task_title,
        })
    }
}

impl StartRequest {
    fn inline(&self) -> Result<Option<Vec<u8>>, ApiProblem> {
        let bytes = match (&self.content, self.encoding.as_deref()) {
            (None, None) => return Ok(None),
            (Some(content), Some("utf-8")) => content.as_bytes().to_vec(),
            (Some(content), Some("base64")) => BASE64_STANDARD
                .decode(content)
                .map_err(|_| ApiProblem::invalid("content", "invalid", "Expected base64 bytes."))?,
            (None, Some(_)) => {
                return Err(ApiProblem::invalid(
                    "content",
                    "required",
                    "Content is required with encoding.",
                ));
            }
            (Some(_), None) => {
                return Err(ApiProblem::invalid(
                    "encoding",
                    "required",
                    "Encoding is required with content.",
                ));
            }
            (_, Some(_)) => {
                return Err(ApiProblem::invalid(
                    "encoding",
                    "invalid",
                    "Expected utf-8 or base64.",
                ));
            }
        };
        if bytes.len() as u64 > INLINE_STORE_LIMIT {
            return Err(ApiProblem::invalid(
                "content",
                "too_large",
                "Send this file's bytes to the upload address.",
            ));
        }
        if bytes.len() as u64 != self.size {
            return Err(ApiProblem::invalid(
                "content",
                "invalid",
                "Decoded content must match size.",
            ));
        }
        Ok(Some(bytes))
    }

    fn file(self) -> Result<NewAgentFileStore, ApiProblem> {
        let file = NewAgentFile::builder()
            .file_name(
                AgentFileName::try_from(self.name)
                    .map_err(|error| ApiProblem::invalid("name", "invalid", error.to_string()))?,
            )
            .summary(
                AgentFileSummary::try_from(self.description).map_err(|error| {
                    ApiProblem::invalid("description", "invalid", error.to_string())
                })?,
            )
            .role(self.role)
            .text(self.text)
            .build();
        Ok(NewAgentFileStore {
            file,
            size: self.size,
        })
    }
}

pub(super) async fn start<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(request): ApiJson<StartRequest, INLINE_START_BODY>,
) -> Result<Response, ApiProblem> {
    if request.capture {
        return Err(feature_unsupported("evidence copies").into());
    }
    let content = request.inline()?;
    let input = request.file()?;
    let store = state
        .library()
        .run_write(async |write| {
            start_agent_file_store(
                write,
                state.file_streams(),
                &caller,
                TaskTarget {
                    path_space: Some(&path.space),
                    task_id: path.task.expose(),
                },
                input,
            )
            .await
        })
        .await?;
    let Some(content) = content else {
        return Ok((StatusCode::CREATED, Json(StoreAnswer::try_from(store)?)).into_response());
    };
    let at = FileAt {
        space: &path.space,
        file: &store.id,
    };
    put_agent_file_part(
        state.library(),
        state.file_streams(),
        &caller,
        StorePart {
            at: at.clone(),
            store: &store.id,
            offset: 0,
        },
        stream::iter([Ok(content.into())]).boxed(),
    )
    .await?;
    let file = report_agent_file(
        state.library(),
        state.file_streams(),
        &caller,
        StoreReport {
            at: Some(at),
            store: &store.id,
            sent: store.declared_size,
        },
    )
    .await?;
    Ok((StatusCode::CREATED, Json(FileAnswer::try_from(file)?)).into_response())
}
