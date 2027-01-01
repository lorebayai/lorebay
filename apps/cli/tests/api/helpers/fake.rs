use std::path::Path;
use std::process::Output;

use serde_json::{Value, json};
use tokio::process::Command;
use uuid::Uuid;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

use super::{CliHome, api, oauth};

pub struct FakeServer {
    pub server: MockServer,
    pub home: CliHome,
    pub url: String,
    pub namespace_id: String,
    pub person_id: String,
    pub username: String,
    pub access_token: String,
    pub refresh_token: String,
}

impl FakeServer {
    pub async fn start() -> Self {
        let fake = Self::unauthenticated().await;
        fake.seed_credentials(&fake.home.home());
        fake
    }

    pub async fn unauthenticated() -> Self {
        let server = MockServer::start().await;
        let url = server.uri();
        let home = CliHome::new();
        let fake = Self {
            server,
            home,
            url,
            namespace_id: Uuid::now_v7().to_string(),
            person_id: Uuid::now_v7().to_string(),
            username: "alice".to_owned(),
            access_token: "fake-access-token".to_owned(),
            refresh_token: "fake-refresh-token".to_owned(),
        };
        fake.mount_discovery(fake.default_discovery()).await;
        fake.mount_metadata().await;
        fake
    }

    pub fn discovery_with(&self, surfaces: &[&str], limits: Option<Value>) -> Value {
        let mut discovery = json!({
            "edition": "self-hosted",
            "extensions": [],
            "bases": {
                "web": self.url,
                "api": format!("{}/api", self.url),
                "mcp": format!("{}/mcp", self.url),
                "previews": null,
            },
            "surfaces": surfaces,
            "commands": [{"group": "server", "verb": "setup-link"}],
        });
        if let Some(limits) = limits {
            discovery["limits"] = limits;
        }
        discovery
    }

    pub fn default_discovery(&self) -> Value {
        self.discovery_with(
            &[
                "web",
                "web_api",
                "cli_sign_in",
                "oauth",
                "goals",
                "feed",
                "mutes",
                "inbox",
                "audit_log",
                "file_search",
                "pins",
                "profile",
                "account_deletion",
                "comments",
                "search_by_key",
                "search_by_name",
                "server_settings",
                "tokens",
            ],
            Some(json!({
                "step": "10m",
                "write_replay": "30d",
                "request_timeout": "30s",
                "hook": {"refresh_every": "1h"},
                "texts": {"title": 200, "name": 100},
            })),
        )
    }

    pub async fn mount_discovery(&self, discovery: Value) {
        Mock::given(method("GET"))
            .and(path("/v1/discovery"))
            .respond_with(ResponseTemplate::new(200).set_body_json(discovery))
            .mount(&self.server)
            .await;
    }

    pub async fn mount_metadata(&self) {
        let api_base = format!("{}/api", self.url);
        let metadata = json!({
            "issuer": api_base,
            "authorization_endpoint": format!("{}{}", self.url, oauth("/authorize")),
            "token_endpoint": format!("{}{}", self.url, oauth("/token")),
            "device_authorization_endpoint": format!("{}{}", self.url, oauth("/device")),
        });
        Mock::given(method("GET"))
            .and(path("/.well-known/oauth-authorization-server/api"))
            .respond_with(ResponseTemplate::new(200).set_body_json(metadata))
            .mount(&self.server)
            .await;
    }

    pub fn seed_credentials(&self, dir: &Path) {
        let discovery = self.default_discovery();
        let tokens = json!({
            "access_token": self.access_token,
            "refresh_token": self.refresh_token,
            "expires_in": 900,
            "token_type": "Bearer",
            "namespace": "team",
            "namespace_id": self.namespace_id,
        });
        let namespace = json!({
            "id": self.namespace_id,
            "slug": "team",
            "name": "Team",
            "kind": "org",
            "person_id": self.person_id,
        });
        self.home.write_fixture_credentials(
            &dir.join(super::CREDENTIALS_FILE),
            &self.url,
            (&discovery, &tokens, &namespace),
        );
    }

    pub async fn mount_json(&self, verb: &str, route: &str, status: u16, body: Value) {
        let response = if body.is_null() {
            ResponseTemplate::new(status)
        } else {
            ResponseTemplate::new(status).set_body_json(body)
        };
        Mock::given(method(verb))
            .and(path(route))
            .respond_with(response)
            .mount(&self.server)
            .await;
    }

    pub async fn mount_write_outcome(&self, body: Value) {
        Mock::given(method("POST"))
            .and(path_regex(
                r"^/api/v1/namespaces/[^/]+/write-keys/[^/]+/outcome$",
            ))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(&self.server)
            .await;
    }

    pub async fn mount_namespace_reads(&self) {
        let ns_body = json!({
            "id": self.namespace_id,
            "slug": "team",
            "name": "Team",
            "kind": "org",
            "address": format!("{}/team", self.url),
            "role": "admin",
            "permissions": ["manage_people"],
            "person_id": self.person_id,
        });
        let people_body = json!({
            "items": [{
                "id": self.person_id,
                "username": self.username,
                "name": self.username,
                "role": "admin",
            }],
            "next_cursor": null,
        });
        for ns_ref in ["team", self.namespace_id.as_str()] {
            let ns_path = format!("/api{}", api(&format!("/namespaces/{ns_ref}")));
            self.mount_json("GET", &ns_path, 200, ns_body.clone()).await;
            self.mount_json(
                "GET",
                &format!("{ns_path}/people"),
                200,
                people_body.clone(),
            )
            .await;
        }
    }

    pub async fn mount_device_login(&self, namespace: &str, namespace_id: &str, token: &str) {
        self.mount_device_login_as(namespace, namespace_id, &self.person_id, token)
            .await;
    }

    pub async fn mount_device_login_as(
        &self,
        namespace: &str,
        namespace_id: &str,
        person_id: &str,
        token: &str,
    ) {
        self.mount_json(
            "POST",
            "/api/oauth/device",
            200,
            json!({
                "device_code": format!("dev-{namespace}"),
                "user_code": "ABCD-1234",
                "verification_uri": format!("{}/sign-in/code", self.url),
                "verification_uri_complete": format!("{}/sign-in/code?code=ABCD-1234", self.url),
                "expires_in": 600,
                "interval": 1,
            }),
        )
        .await;
        self.mount_json(
            "POST",
            "/api/oauth/token",
            200,
            json!({
                "access_token": token,
                "refresh_token": format!("refresh-{token}"),
                "expires_in": 900,
                "token_type": "Bearer",
                "namespace": namespace,
                "namespace_id": namespace_id,
            }),
        )
        .await;
        self.mount_device_namespace(namespace, namespace_id, person_id)
            .await;
        self.mount_json("DELETE", "/api/v1/sign-in", 200, json!({}))
            .await;
    }

    async fn mount_device_namespace(&self, namespace: &str, namespace_id: &str, person_id: &str) {
        let ns_body = json!({
            "id": namespace_id,
            "slug": namespace,
            "name": if namespace == "team" { "Team" } else { namespace },
            "kind": if namespace == "team" { "org" } else { "personal" },
            "person_id": person_id,
        });
        let people_body = json!({
            "items": [{
                "id": person_id,
                "username": self.username,
                "name": self.username,
                "role": "admin",
            }],
            "next_cursor": null,
        });
        for ns_ref in [namespace, namespace_id] {
            let root = format!("/api{}", api(&format!("/namespaces/{ns_ref}")));
            self.mount_json("GET", &root, 200, ns_body.clone()).await;
            self.mount_json("GET", &format!("{root}/people"), 200, people_body.clone())
                .await;
        }
    }

    pub async fn reset_default(&self) {
        self.server.reset().await;
        self.mount_discovery(self.default_discovery()).await;
        self.mount_metadata().await;
    }

    pub fn cli(&self, arguments: &[&str]) -> Command {
        self.home.cli(arguments)
    }

    pub async fn run(&self, arguments: &[&str]) -> Output {
        self.home.run(arguments).await
    }

    pub fn credentials(&self) -> Value {
        self.home.credentials()
    }

    pub fn save_credentials(&self, entry: &Value) {
        self.home.save_credentials(entry);
    }
}
