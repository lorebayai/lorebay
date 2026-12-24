use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use axum::Router;
use axum::routing::get;
use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_config::Checks;
use lorebay_core::{
    AllowAll, Allowance, Entitlements, EntitlementsCapabilities, FreedBytes, Limit, LimitSubject,
    Preview, Refusal, RefusalKind, StorageOrigin, StoreAsk, WriteAsk, WriteOperation,
};
use lorebay_http::ProblemResponse;
use lorebay_messages::{HostCatalogs, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{
    HostRoute, Listener, Server, ServerAdmin, ServerError, ServerListeners, catalogs,
};
use sea_orm::{DatabaseExecutor, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::{
    Fixture, browser_session, json_call, oauth_agent_connection, sign_in_config,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, request, request_headers, serve};
use crate::{REQUEST_TIMEOUT, STARTUP_TIMEOUT};

mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "reference",
            "ref-gone = This item is gone.\n    .title = Gone\n\
             ref-kept = People stay here.\nref-kept-files = Their files stay.\n",
        ),
        File::new(
            "qaa",
            "reference",
            "ref-gone = «This item is gone.»\n    .title = «Gone»\n\
             ref-kept = «Qaa people.»\nref-kept-files = «Qaa files.»\n",
        ),
    ];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
    pub static REPEATED: Catalog = Catalog::new(&[
        File::new("en", "first", "ref-twice = Once.\n"),
        File::new("en", "second", "ref-twice = Twice.\n"),
    ]);
}

const HOST: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&messages::MESSAGES],
};
const REPEATING_HOST: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&messages::REPEATED],
};

/// Refuses new spaces and people removals in the Host's own words, once armed.
#[derive(Default)]
struct KeptPeople {
    armed: AtomicBool,
}

impl KeptPeople {
    fn refusal() -> Refusal {
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code("ref.kept")
            .sentence(message!(messages, "ref-kept"))
            .build()
    }
}

impl Entitlements for KeptPeople {
    fn allow<'a>(
        &'a self,
        _: &'a DatabaseTransaction,
        _: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let allowance = if self.armed.load(Ordering::SeqCst) {
            Allowance::Refused(Self::refusal())
        } else {
            Allowance::Allowed
        };
        ready(Ok(allowance)).boxed()
    }

    fn audit_enabled<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        AllowAll.audit_enabled(connection, tenant_id, at)
    }

    fn capabilities(&self) -> EntitlementsCapabilities {
        EntitlementsCapabilities {
            limits_shown: false,
            operations: &[WriteOperation::CreateSpace, WriteOperation::RemovePerson],
        }
    }

    fn limits<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, Result<Vec<Limit>>> {
        AllowAll.limits(connection, subject)
    }

    fn preview<'a>(
        &'a self,
        _: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, Result<Preview>> {
        let preview = if ask.operation == WriteOperation::RemovePerson {
            Preview::builder()
                .lines(vec![message!(messages, "ref-kept-files")])
                .refusal(Some(Self::refusal()))
                .build()
        } else {
            Preview::default()
        };
        ready(Ok(preview)).boxed()
    }

    fn check_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        AllowAll.check_store(transaction, store)
    }

    fn settle_store<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        store_id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.settle_store(transaction, store_id, size, origin)
    }

    fn free_bytes<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        freed: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, Result<()>> {
        AllowAll.free_bytes(transaction, freed, origin)
    }
}

#[tokio::test]
async fn host_port_refusal_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    let admin = ServerAdmin::builder().name("Alice").username("alice");
    fixture.config.server_admins = vec![admin.build()];
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    // People from a Users file can't be removed.
    fixture.config.users_file = None;
    let host = Arc::new(KeptPeople::default());
    host.armed.store(true, Ordering::SeqCst);
    let builder = Server::builder(fixture.config.clone())
        .catalogs(HOST)
        .entitlements(host);
    let (serving, (public, _, _)) = serve(builder).await;
    let public = public.unwrap();
    let list = ("GET", "/api/v1/namespaces/team/people");
    let people = json_call(public, list, &alice, Value::Null, 200).await;
    let items = people["items"].as_array().unwrap();
    let bob = items.iter().find(|person| person["username"] == "bob");
    let path = format!(
        "/api/v1/namespaces/team/people/{}",
        bob.unwrap()["id"].as_str().unwrap()
    );
    let asked = format!("Authorization: Bearer {alice}\r\nAccept-Language: qaa\r\n");

    let preview = request_headers(public, "DELETE", &path, "", &asked).await;
    let refused = request_headers(public, "DELETE", &path, r#"{"confirm":true}"#, &asked).await;

    let preview = mounted_body(&preview, 422);
    let items = preview["preview"].as_array().unwrap();
    assert!(items.contains(&json!("«Qaa files.»")), "{preview}");
    assert_eq!(items.last().unwrap()["sentence"], "«Qaa people.»");
    assert_eq!(mounted_body(&refused, 403)["detail"], "«Qaa people.»");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn host_port_refusal_is_english_over_mcp() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let host = Arc::new(KeptPeople::default());
    let builder = users_file_builder(fixture.config.clone())
        .catalogs(HOST)
        .entitlements(host.clone());
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    let team = json!({"name":"Team"});
    json_call(internal, ("POST", spaces), &alice, team, 201).await;
    let path = format!("{spaces}/team/join-prompt?tool=claude-code");
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let agent = oauth_agent_connection((public, internal), &alice, &prompt, "Claude Code").await;
    host.armed.store(true, Ordering::SeqCst);

    let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
        "name":"create_space","arguments":{"name":"Plans","agent_name":"Harbor"}}});
    let headers = "Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Protocol-Version: 2025-03-26\r\nMcp-Method: tools/call\r\nAccept-Language: qaa\r\n";
    let request = (
        "POST",
        "/mcp/team",
        Some(&*agent),
        headers,
        &*call.to_string(),
    );
    let refused = mounted_request(public, request).await;

    assert!(refused.contains("People stay here."), "{refused}");
    assert!(!refused.contains("Qaa"), "{refused}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn host_refusal_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let route = HostRoute::builder()
        .listener(Listener::Public)
        .path("/docs")
        .router(Router::new().route("/gone", get(gone)))
        .build();
    let builder = Server::builder(fixture.config.clone())
        .catalogs(HOST)
        .routes(vec![route]);
    let (serving, (public, _, _)) = serve(builder).await;

    let response = request_headers(
        public.unwrap(),
        "GET",
        "/docs/gone",
        "",
        "Accept-Language: qaa\r\n",
    )
    .await;

    let body = body(&response);
    assert_eq!(body["title"], "«Gone»", "{response}");
    assert_eq!(body["detail"], "«This item is gone.»", "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn readiness_refusal_names_its_language() {
    let fixture = Fixture::new().await;
    let listeners = ServerListeners::builder()
        .public(TcpListener::bind("127.0.0.1:0").await.unwrap())
        .internal(TcpListener::bind("127.0.0.1:0").await.unwrap())
        .render(TcpListener::bind("127.0.0.1:0").await.unwrap())
        .build();
    let public = listeners.public.as_ref().unwrap().local_addr().unwrap();
    let (shutdown, stopping) = oneshot::channel::<()>();
    let server = Server::builder(fixture.config.clone());
    let serving = tokio::spawn(server.serve(listeners, async { stopping.await.unwrap() }));
    timeout(STARTUP_TIMEOUT, request(public, "GET", "/healthz", ""))
        .await
        .unwrap();

    shutdown.send(()).unwrap();
    let refused = async {
        loop {
            let asked = "Accept-Language: qaa\r\n";
            let response = request_headers(public, "GET", "/readyz", "", asked).await;
            if response.starts_with("HTTP/1.1 503 ") {
                break response;
            }
        }
    };
    let response = timeout(REQUEST_TIMEOUT, refused).await.unwrap();

    assert!(response.contains("content-language: qaa\r\n"), "{response}");
    assert!(response.contains("vary: Accept-Language\r\n"), "{response}");
    let served = timeout(STARTUP_TIMEOUT, serving).await.unwrap().unwrap();
    served.unwrap();
    fixture.close().await;
}

#[tokio::test]
async fn discovery_gives_default_language() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.default_language = "qaa".into();
    let (serving, (public, _, _)) = serve(Server::builder(fixture.config.clone())).await;

    let response = request(public.unwrap(), "GET", "/v1/discovery", "").await;

    assert_eq!(body(&response)["default_language"], "qaa", "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn startup_refuses_bad_catalogs() {
    let fixture = Fixture::new().await;
    let codes = ["ref.shared_id", "ref.shared.id"].map(|code| ErrorCode {
        code,
        status: 409,
        title: "Conflict",
        exit_code: 5,
    });
    let cases = [
        (
            Server::builder(fixture.config.clone()).catalogs(REPEATING_HOST),
            "ref-twice",
        ),
        (
            Server::builder(fixture.config.clone()).problem_codes(codes.to_vec()),
            "ref-shared-id",
        ),
    ];

    for (builder, named) in cases {
        let error = builder.build().await.unwrap_err();

        assert!(error.downcast_ref::<ServerError>().is_some(), "{error}");
        assert!(error.to_string().contains(named), "{error}");
    }
    fixture.close().await;
}

#[tokio::test]
async fn startup_reports_language_settings_together() {
    let fixture = Fixture::new().await;
    let mut wrong = fixture.config.clone();
    wrong.default_language = "fr".into();
    wrong.http.accept_language_entries = 0;
    let mut checks = Checks::new(Vec::new());
    wrong.check(&mut checks.root());
    let loaded = checks.finish().unwrap_err().to_string();
    let built = Server::builder(wrong).build().await.unwrap_err();

    for message in [loaded, built.to_string()] {
        for line in [
            "http.accept_language_entries is 0. Allowed: 1 to 100.",
            "default_language isn't valid. Allowed: an offered language (en",
        ] {
            assert!(message.contains(line), "{message}");
        }
    }
    fixture.close().await;
}

#[test]
fn catalogs_are_complete() {
    assert_eq!(catalogs(None).check(), Vec::<String>::new());
}

async fn gone() -> ProblemResponse {
    let code = ErrorCode {
        code: "ref.gone",
        status: 410,
        title: "Gone",
        exit_code: 4,
    };
    Problem::builder()
        .code(code)
        .detail(message!(messages, "ref-gone"))
        .build()
        .into()
}

fn body(response: &str) -> Value {
    let (_, body) = response.split_once("\r\n\r\n").unwrap();
    serde_json::from_str(body).unwrap()
}
