use std::io;
use std::result::Result as StdResult;

use lorebay_types::{
    CALLER_ACCOUNT_DELETED_CODE, CALLER_ACCOUNT_STOPPED_CODE, CLI_SIGN_IN_ENDED_CODE,
};
use serde_json::{Value, json};
use thiserror::Error;

use crate::constants::{
    CLI_BROWSER_STEP, CLI_CANCELLED, CLI_CONNECTION, CLI_CREDENTIALS, CLI_LOGIN_REQUIRED,
    CLI_USAGE, CODE, CONNECTION_EXIT, DETAIL, EXIT_CODE, FAILURE_EXIT, FEATURE_UNSUPPORTED,
    LOGIN_REQUIRED_EXIT, NOT_FOUND_EXIT, NOT_FOUND_GENERIC, UNSUPPORTED_EXIT, USAGE_EXIT,
    WAITING_EXIT,
};

pub(crate) type Result<T> = StdResult<T, Failure>;

#[derive(Debug, Error)]
pub(crate) enum Failure {
    #[error(transparent)]
    Credentials(#[from] io::Error),
    #[error("{detail}")]
    Local {
        code: &'static str,
        detail: String,
        preview: Option<Value>,
        confirmation: Option<String>,
    },
    #[error("Server refused the operation")]
    Server { body: Value, exit: u8 },
    #[error("{0}")]
    Usage(String),
}

impl Failure {
    pub fn server(body: Value) -> Self {
        let exit = body[EXIT_CODE]
            .as_u64()
            .and_then(|exit| u8::try_from(exit).ok())
            .unwrap_or(FAILURE_EXIT);
        Self::Server { body, exit }
    }

    pub fn local(code: &'static str, detail: impl Into<String>) -> Self {
        Self::Local {
            code,
            detail: detail.into(),
            preview: None,
            confirmation: None,
        }
    }

    pub fn local_with_preview(self, preview: Value) -> Self {
        match self {
            Self::Local { code, detail, .. } => Self::Local {
                code,
                detail,
                preview: Some(preview),
                confirmation: None,
            },
            other => other,
        }
    }

    pub fn local_with_confirmation(self, preview: Value, confirmation: String) -> Self {
        match self {
            Self::Local { code, detail, .. } => Self::Local {
                code,
                detail,
                preview: Some(preview),
                confirmation: Some(confirmation),
            },
            other => other,
        }
    }

    pub fn login_required() -> Self {
        Self::local(
            CLI_LOGIN_REQUIRED,
            "No active sign-in; run `lorebay login --server <server>` again.",
        )
    }

    pub fn not_found() -> Self {
        Self::local(
            NOT_FOUND_GENERIC,
            "It doesn't exist or you don't have access.",
        )
    }

    pub fn connection(error: reqwest::Error) -> Self {
        let host = error
            .url()
            .and_then(|url| url.host_str())
            .unwrap_or("the server");
        Self::local(
            CLI_CONNECTION,
            if error.is_timeout() {
                format!("The request to {host} timed out.")
            } else {
                format!("Could not connect to {host} or verify its certificate.")
            },
        )
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_)
            | Self::Local {
                code: CLI_USAGE | CLI_CANCELLED,
                ..
            } => USAGE_EXIT,
            Self::Local {
                code: CLI_LOGIN_REQUIRED,
                ..
            } => LOGIN_REQUIRED_EXIT,
            Self::Local {
                code: NOT_FOUND_GENERIC,
                ..
            } => NOT_FOUND_EXIT,
            Self::Local {
                code: CLI_BROWSER_STEP,
                ..
            } => WAITING_EXIT,
            Self::Local {
                code: FEATURE_UNSUPPORTED,
                ..
            } => UNSUPPORTED_EXIT,
            Self::Local {
                code: CLI_CONNECTION,
                ..
            } => CONNECTION_EXIT,
            Self::Server { exit, .. } => *exit,
            _ => FAILURE_EXIT,
        }
    }

    pub fn body(&self) -> Value {
        let mut body = match self {
            Self::Usage(detail) => json!({(CODE): CLI_USAGE, (DETAIL): detail}),
            Self::Credentials(_) => json!({(CODE): CLI_CREDENTIALS, (DETAIL): self.to_string()}),
            Self::Local {
                code,
                detail,
                preview,
                confirmation,
            } => {
                let mut body = json!({(CODE): code, (DETAIL): detail});
                if let Some(preview) = preview {
                    body["preview"] = preview.clone();
                }
                if let Some(confirmation) = confirmation {
                    body["confirmation"] = json!(confirmation);
                }
                body
            }
            Self::Server { body, .. } => body.clone(),
        };
        body[EXIT_CODE] = json!(self.exit_code());
        body
    }

    pub fn human(&self) -> String {
        let body = self.body();
        let detail = body[DETAIL]
            .as_str()
            .unwrap_or("The server refused the operation.");
        let mut parts = vec![detail.to_owned()];
        if let Some(errors) = body["errors"].as_array() {
            parts.extend(
                errors
                    .iter()
                    .filter_map(|error| error[DETAIL].as_str())
                    .filter(|text| !detail.starts_with(text) && !detail.ends_with(text))
                    .map(str::to_owned),
            );
        }
        parts.join(": ")
    }

    pub fn is_ended(&self) -> bool {
        matches!(
            self.body()[CODE].as_str(),
            Some(CLI_SIGN_IN_ENDED_CODE | CALLER_ACCOUNT_DELETED_CODE)
        )
    }

    pub fn is_stopped(&self) -> bool {
        self.body()[CODE].as_str() == Some(CALLER_ACCOUNT_STOPPED_CODE)
    }

    pub fn require_login(self) -> Self {
        let mut body = self.body();
        body[EXIT_CODE] = json!(LOGIN_REQUIRED_EXIT);
        Self::Server {
            body,
            exit: LOGIN_REQUIRED_EXIT,
        }
    }

    pub fn context(self, context: &str) -> Self {
        let exit = self.exit_code();
        let mut body = self.body();
        let detail = body[DETAIL].as_str().map_or_else(
            || context.to_owned(),
            |detail| format!("{detail} {context}"),
        );
        body[DETAIL] = json!(detail);
        Self::Server { body, exit }
    }
}
