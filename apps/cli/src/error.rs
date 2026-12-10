use std::io;
use std::result::Result as StdResult;

use lorebay_types::{CALLER_ACCOUNT_DELETED_CODE, CLI_SIGN_IN_ENDED_CODE};
use serde_json::{Value, json};
use thiserror::Error;

use crate::constants::{
    CLI_CANCELLED, CLI_CONNECTION, CLI_CREDENTIALS, CLI_LOGIN_REQUIRED, CLI_USAGE, CODE,
    FEATURE_UNSUPPORTED, LOGIN_HINT,
};

pub(crate) type Result<T> = StdResult<T, Failure>;

#[derive(Debug, Error)]
pub(crate) enum Failure {
    #[error(transparent)]
    Credentials(#[from] io::Error),
    #[error("{detail}")]
    Local { code: &'static str, detail: String },
    #[error("Server refused the operation")]
    Server { body: Value, exit: u8 },
    #[error("{0}")]
    Usage(String),
}

impl Failure {
    pub fn server(body: Value) -> Self {
        let exit = body["exit_code"]
            .as_u64()
            .and_then(|exit| u8::try_from(exit).ok())
            .unwrap_or(1);
        Self::Server { body, exit }
    }

    pub fn local(code: &'static str, detail: impl Into<String>) -> Self {
        Self::Local {
            code,
            detail: detail.into(),
        }
    }

    pub fn login_required() -> Self {
        Self::local(
            CLI_LOGIN_REQUIRED,
            "No active sign-in; run `lorebay login` again.",
        )
    }

    pub fn connection(error: reqwest::Error) -> Self {
        Self::local(
            CLI_CONNECTION,
            if error.is_timeout() {
                "The server request timed out."
            } else {
                "Could not connect to the server or verify its certificate."
            },
        )
    }

    pub fn exit_code(&self) -> u8 {
        match self {
            Self::Usage(_)
            | Self::Local {
                code: CLI_USAGE | CLI_CANCELLED,
                ..
            } => 2,
            Self::Local {
                code: CLI_LOGIN_REQUIRED,
                ..
            } => 3,
            Self::Local {
                code: FEATURE_UNSUPPORTED,
                ..
            } => 7,
            Self::Local {
                code: CLI_CONNECTION,
                ..
            } => 8,
            Self::Server { exit, .. } => *exit,
            _ => 1,
        }
    }

    pub fn body(&self) -> Value {
        let mut body = match self {
            Self::Usage(detail) => json!({(CODE): CLI_USAGE, "detail": detail}),
            Self::Credentials(_) => json!({(CODE): CLI_CREDENTIALS, "detail": self.to_string()}),
            Self::Local { code, detail } => json!({(CODE): code, "detail": detail}),
            Self::Server { body, .. } => body.clone(),
        };
        body["exit_code"] = json!(self.exit_code());
        body
    }

    pub fn human(&self) -> String {
        let body = self.body();
        let mut parts = vec![format!(
            "{} (exit {}): {}",
            body[CODE].as_str().unwrap_or(CLI_CONNECTION),
            self.exit_code(),
            body["detail"]
                .as_str()
                .unwrap_or("The server refused the operation.")
        )];
        if let Some(errors) = body["errors"].as_array() {
            parts.extend(
                errors
                    .iter()
                    .filter_map(|error| error["detail"].as_str())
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

    pub fn require_login(self) -> Self {
        let mut body = self.context(LOGIN_HINT).body();
        body["exit_code"] = json!(3);
        Self::Server { body, exit: 3 }
    }

    pub fn context(self, context: &str) -> Self {
        let exit = self.exit_code();
        let mut body = self.body();
        let detail = body["detail"].as_str().map_or_else(
            || context.to_owned(),
            |detail| format!("{detail} {context}"),
        );
        body["detail"] = json!(detail);
        Self::Server { body, exit }
    }
}
