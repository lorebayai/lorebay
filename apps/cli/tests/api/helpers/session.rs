use std::fs::{DirBuilder, OpenOptions};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process::Output;
use std::time::{SystemTime, UNIX_EPOCH};

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
use tokio::process::Child;
use uuid::Uuid;

use super::{CLIENT_ID, CREDENTIALS_FILE, Server, api, oauth};

const DEVICE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

impl Server {
    pub async fn signed_in() -> Self {
        Self::signed_in_with(json!({})).await
    }

    pub async fn signed_in_with(settings: Value) -> Self {
        let server = Self::launch(settings).await;
        server.seed_cli_sign_in(&server.username).await;
        server
    }

    /// Confirms each step-up the command asks for in a browser session, then returns its output.
    pub async fn finish_confirming(&self, mut child: Child, actions: &[&str]) -> Output {
        let browser = self.web_session(&self.username).await;
        let mut stderr = BufReader::new(child.stderr.take().unwrap());
        let mut log = Vec::new();
        for action in actions {
            let code = loop {
                let mut line = String::new();
                assert_ne!(
                    stderr.read_line(&mut line).await.unwrap(),
                    0,
                    "{}",
                    String::from_utf8_lossy(&log)
                );
                log.extend_from_slice(line.as_bytes());
                if let Some(code) = line.trim().strip_prefix("Enter this code: ") {
                    break code.to_owned();
                }
            };
            let path = format!("/v1/me/device-requests/{code}");
            let step = self
                .internal_json(Method::GET, &path, Value::Null, Some(&browser))
                .await;
            let question = format!(
                "Confirm {action} from the Lorebay CLI on an unnamed computer? Code {code}"
            );
            assert_eq!(step["step"]["question"], question);
            self.internal_json(
                Method::POST,
                &path,
                json!({"decision":"confirm"}),
                Some(&browser),
            )
            .await;
        }
        stderr.read_to_end(&mut log).await.unwrap();
        let mut output = child.wait_with_output().await.unwrap();
        output.stderr = log;
        output
    }

    pub async fn seed_cli_sign_in(&self, username: &str) {
        let home = if username == self.username {
            self.home()
        } else {
            self.directory.path().join(username)
        };
        self.seed_cli_sign_in_at(username, &home).await;
    }

    pub async fn seed_cli_sign_in_at(&self, username: &str, home: &Path) {
        let credentials = home.join(CREDENTIALS_FILE);
        if credentials.try_exists().unwrap() {
            return;
        }
        let discovery = self
            .json(Method::GET, "/v1/discovery", Value::Null, None)
            .await;
        let resource = discovery["bases"]["api"].as_str().unwrap();
        let response = self
            .client
            .post(format!("{}{}", self.url, oauth("/device")))
            .form(&[("client_id", CLIENT_ID)])
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let request: Value = response.json().await.unwrap();
        self.decide_device_as(request["user_code"].as_str().unwrap(), "confirm", username)
            .await;
        let tokens = self
            .token(&[
                ("grant_type", DEVICE_GRANT),
                ("client_id", CLIENT_ID),
                ("device_code", request["device_code"].as_str().unwrap()),
                ("resource", resource),
            ])
            .await;
        let path = api(&format!(
            "/namespaces/{}",
            tokens["namespace"].as_str().unwrap()
        ));
        let token = tokens["access_token"].as_str();
        let namespace = self.json(Method::GET, &path, Value::Null, token).await;
        self.write_fixture_credentials(&credentials, &discovery, &tokens, &namespace);
    }

    fn write_fixture_credentials(
        &self,
        credentials: &Path,
        discovery: &Value,
        tokens: &Value,
        namespace: &Value,
    ) {
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(credentials.parent().unwrap())
            .unwrap();
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(credentials)
            .unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let expires_at = now + tokens["expires_in"].as_u64().unwrap();
        let mut sign_in = json!({
            "id": Uuid::now_v7(),
            "namespace": tokens["namespace"],
            "namespace_id": namespace["id"],
            "person_id": namespace["person_id"],
            "surfaces": discovery["surfaces"],
            "pending": [],
            "bases": discovery["bases"],
            "token_endpoint": format!("{}{}", self.url, oauth("/token")),
            "access_token": tokens["access_token"],
            "refresh_token": tokens["refresh_token"],
            "expires_at": expires_at,
            "limits_fetched_at": now,
        });
        if let Some(limits) = discovery.get("limits").filter(|limits| limits.is_object()) {
            sign_in["limits"] = json!({
                "step": limits["step"],
                "write_replay": limits["write_replay"],
                "request_timeout": limits["request_timeout"],
                "hook": {"refresh_every": limits["hook"]["refresh_every"]},
                "texts": {"title": limits["texts"]["title"], "name": limits["texts"]["name"]},
            });
        }
        if let Some(advertised) = discovery["commands"]
            .as_array()
            .filter(|commands| !commands.is_empty())
        {
            let commands: Vec<_> = advertised
                .iter()
                .map(|command| json!({"group": command["group"], "verb": command["verb"]}))
                .collect();
            sign_in["commands"] = json!(commands);
        }
        serde_json::to_writer(
            file,
            &json!({
                "current": {"server": discovery["bases"]["api"], "namespace": namespace["id"]},
                "sign_ins": [sign_in]
            }),
        )
        .unwrap();
    }
}
