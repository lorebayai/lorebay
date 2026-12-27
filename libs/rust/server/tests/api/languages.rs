use std::net::SocketAddr;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Router;
use axum::routing::get;
use lorebay_config::Checks;
use lorebay_core::HostRequestKind;
use lorebay_http::ProblemResponse;
use lorebay_messages::{HostCatalogs, Locale, message, message_id};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, Server, ServerError, ServerListeners, catalogs};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::{sleep, timeout};

use uuid::Uuid;

use crate::agent_creates::{JoinPolicy, planner};
use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::{Fixture, browser_session, json_call, users_file_builder, write_users_file};
use crate::listeners::{configure, request, request_headers, serve};
use crate::writes::TestHostJoinKind;
use crate::{REQUEST_TIMEOUT, STARTUP_TIMEOUT};

pub(super) mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "reference",
            "ref-gone = This item is gone.\n    .title = Gone\n\
             review-required = Review in progress.\n\
             ref-hold = Agent waits for host verification.\n\
             ref-approve = Approve\n\
             ref-decline = Decline\n",
        ),
        File::new(
            "qaa",
            "reference",
            "ref-gone = «This item is gone.»\n    .title = «Gone»\n\
             review-required = «Review in progress.»\n\
             ref-hold = «Agent waits for host verification.»\n",
        ),
    ];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
    pub static REPEATED: Catalog = Catalog::new(&[
        File::new("en", "first", "ref-twice = Once.\n"),
        File::new("en", "second", "ref-twice = Twice.\n"),
    ]);
}

pub(super) const HOST: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&messages::MESSAGES],
};
const INBOX: &str = "/v1/namespaces/team/inbox";
const REPEATING_HOST: HostCatalogs = HostCatalogs {
    locales: &["en"],
    catalogs: &[&messages::REPEATED],
};

#[tokio::test]
async fn knowledge_moved_notice_follows_request_for_current_and_past_versions() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let knowledge = moved_knowledge(internal, &alice).await;
    for (language, notice) in [
        ("en", "This entry moved to docs/Guide."),
        ("qaa", "[qaa] This entry moved to docs/Guide."),
    ] {
        for suffix in ["", "?r=1"] {
            let path = format!("{knowledge}/Guide{suffix}");
            let headers = format!("Accept-Language: {language}\r\n");
            let target = (
                "GET",
                path.as_str(),
                Some(alice.as_str()),
                headers.as_str(),
                "",
            );
            let response = mounted_request(internal, target).await;
            assert_eq!(
                mounted_body(&response, 200)["moved_notice"],
                notice,
                "{response}"
            );
        }
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn knowledge_not_kept_notices_follow_request_with_and_without_move() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let knowledge = moved_knowledge(internal, &alice).await;
    for (language, not_kept, moved) in [
        (
            "qaa",
            "«Version 99 isn't kept. This is version 2.»",
            "[qaa] This entry moved to docs/Guide.",
        ),
        (
            "en",
            "Version 99 isn't kept. This is version 2.",
            "This entry moved to docs/Guide.",
        ),
    ] {
        for (path, moved_notice) in [("Guide", Some(moved)), ("docs/Guide", None)] {
            let path = format!("{knowledge}/{path}?r=99");
            let headers = format!("Accept-Language: {language}\r\n");
            let target = (
                "GET",
                path.as_str(),
                Some(alice.as_str()),
                headers.as_str(),
                "",
            );
            let response = mounted_request(internal, target).await;
            let entry = mounted_body(&response, 200);
            assert_eq!(entry["version"], 2, "{response}");
            assert_eq!(entry["content"], "Welcome", "{response}");
            assert_eq!(entry["not_kept_notice"], not_kept, "{response}");
            assert_eq!(entry["moved_notice"].as_str(), moved_notice, "{response}");
            assert!(
                response.contains(&format!("content-language: {language}\r\n")),
                "{response}"
            );
            assert!(response.contains("vary: Accept-Language\r\n"), "{response}");
        }
    }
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
async fn held_agent_refusal_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let policy = Arc::new(JoinPolicy::default());
    policy.holds.store(true, Ordering::SeqCst);
    let host = Arc::new(TestHostJoinKind(Mutex::new(None)));
    let builder = users_file_builder(fixture.config.clone())
        .catalogs(HOST)
        .caller_policy(policy)
        .request_kinds(vec![host.clone() as Arc<dyn HostRequestKind>]);
    let (serving, (public, internal, _)) = serve(builder).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let path = "/v1/namespaces/team/people";
    let people = json_call(internal, ("GET", path), &alice, Value::Null, 200).await;
    *host.0.lock().unwrap() = people["items"][0]["id"].as_str().map(str::to_owned);
    let (agent, _) = planner((public, internal), &alice, 202).await;

    for (language, detail) in [
        ("qaa", "«Agent waits for host verification.»"),
        ("en", "Agent waits for host verification."),
    ] {
        let headers = format!("Authorization: Bearer {agent}\r\nAccept-Language: {language}\r\n");
        let path = "/api/v1/namespaces/team/spaces/team";
        let response = request_headers(public, "GET", path, "", &headers).await;

        let refused = mounted_body(&response, 403);
        assert_eq!(refused["code"], "agent.join_waiting", "{response}");
        assert_eq!(refused["detail"], detail, "{response}");
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

lorebay_testkit::__fixture_space_hold!(messages);

#[tokio::test]
async fn space_hold_refusal_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice"],
    ));
    let url = fixture.config.database_url.clone().unwrap();
    let builder = users_file_builder(fixture.config.clone()).catalogs(HOST);
    let (serving, (_, internal, _)) = serve(builder).await;
    let alice = browser_session(internal, "alice").await;
    let path = "/v1/namespaces/team/spaces";
    let space = json_call(
        internal,
        ("POST", path),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    hold_review_space(internal, &alice, url.expose(), &space).await;
    for (language, title, detail) in [
        ("qaa", "«Space held»", "«Review in progress.»"),
        ("en", "Space held", "Review in progress."),
    ] {
        let headers = format!("Content-Type: application/json\r\nAccept-Language: {language}\r\n");
        let path = format!("{path}/team");
        let target = (
            "PATCH",
            path.as_str(),
            Some(alice.as_str()),
            headers.as_str(),
            "{\"name\":\"Renamed\"}",
        );
        let response = mounted_request(internal, target).await;
        let refused = mounted_body(&response, 409);
        assert_eq!(refused["code"], "space.held", "{response}");
        assert_eq!(refused["title"], title, "{response}");
        assert_eq!(refused["reason"], "review_required", "{response}");
        assert_eq!(refused["detail"], detail, "{response}");
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn hold_review_space(internal: SocketAddr, alice: &str, url: &str, space: &Value) {
    let path = "/v1/namespaces/team/spaces";
    let tenant = space["namespace"]["id"].as_str().unwrap();
    let id = Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    set_fixture_hold(url.to_owned(), tenant, Some(id), Some("review_required"))
        .await
        .unwrap();
    let held = json_call(
        internal,
        ("GET", &format!("{path}/team")),
        alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(held["hold"]["reason"], "review_required");
    assert_eq!(held["hold"]["values"], json!({}));
    assert_eq!(held["hold"]["sentence"], "Review in progress.");
}

#[tokio::test]
async fn inbox_words_follow_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.bases.web = Some("http://localhost:8080/web".into());
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let builder = users_file_builder(fixture.config.clone());
    let (serving, (_, internal, _)) = serve(builder).await;
    let alice = browser_session(internal, "alice").await;
    sign_in_elsewhere(internal).await;
    let update = first_update(internal, &alice).await;

    for (language, label, text, action) in [
        (
            "qaa",
            "[qaa] Security",
            "[qaa] New sign-in to your Lorebay account\n[qaa] ",
            "[qaa] Sign-in & security",
        ),
        (
            "en",
            "Security",
            "New sign-in to your Lorebay account\n",
            "Sign-in & security",
        ),
    ] {
        let headers = format!("Authorization: Bearer {alice}\r\nAccept-Language: {language}\r\n");
        // Only the single update carries the notice's button.
        for (path, item, button) in [
            (INBOX.to_owned(), "/items/0", None),
            (format!("{INBOX}/{update}"), "", Some(action)),
        ] {
            let response = request_headers(internal, "GET", &path, "", &headers).await;

            let answer = body(&response);
            let notice = answer.pointer(item).unwrap();
            assert_eq!(notice["label"], label, "{response}");
            assert!(
                notice["text"].as_str().unwrap().starts_with(text),
                "{response}"
            );
            assert_eq!(notice["action"]["label"].as_str(), button, "{response}");
            let named = format!("content-language: {language}\r\n");
            assert!(response.contains(&named), "{response}");
            assert!(response.contains("vary: Accept-Language\r\n"), "{response}");
        }
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn decline_field_error_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let path = "/v1/namespaces/team/spaces/team/knowledge/proposals/any/decline";
    let headers = "Content-Type: application/json\r\nAccept-Language: qaa\r\n";
    let input = json!({"hash": "any", "reason": "duplicate"}).to_string();
    let target = ("POST", path, Some(alice.as_str()), headers, input.as_str());

    let response = mounted_request(internal, target).await;

    let refused = mounted_body(&response, 422);
    let detail = &refused["errors"][0]["detail"];
    assert_eq!(detail, "[qaa] Name the duplicate entry.", "{response}");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn member_removal_refusal_follows_request() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice", "bob"]);
    fixture.config.users_file = Some(users);
    let (serving, (_, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let alice = browser_session(internal, "alice").await;
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        &alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let members = format!("{spaces}/team/members");
    let member = json!({"person":"bob","role":"contributor"});
    json_call(internal, ("POST", &members), &alice, member, 201).await;
    let path = format!("{members}/bob");
    for (language, detail, preview) in [
        (
            "qaa",
            "[qaa] Confirm this member removal.",
            "[qaa] bob loses access to Team now.",
        ),
        (
            "en",
            "Confirm this member removal.",
            "bob loses access to Team now.",
        ),
    ] {
        let headers = format!("Content-Type: application/json\r\nAccept-Language: {language}\r\n");
        let target = (
            "DELETE",
            path.as_str(),
            Some(alice.as_str()),
            headers.as_str(),
            "{}",
        );
        let response = mounted_request(internal, target).await;

        let refused = mounted_body(&response, 422);
        assert_eq!(refused["detail"], detail, "{response}");
        assert_eq!(refused["code"], "validation.failed", "{response}");
        assert_eq!(refused["errors"][0]["field"], "confirm", "{response}");
        assert_eq!(refused["errors"][0]["code"], "required", "{response}");
        assert_eq!(refused["errors"][0]["detail"], detail, "{response}");
        assert_eq!(refused["preview"][0], preview, "{response}");
        assert_eq!(
            refused["preview"][1], "bob's work stays marked as theirs.",
            "{response}"
        );
    }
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
    wrong.http.accept_language_entries = Some(0);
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

#[test]
fn request_and_join_codes_have_titles() {
    let catalogs = catalogs(None);
    for (code, title) in [
        ("agent.name_other_vendor", "Agent operation refused"),
        ("agent.name_taken", "Agent operation refused"),
        ("agent.not_waiting", "Agent not waiting"),
        ("agent.sign_in_has_agent", "Agent operation refused"),
        ("agent_sign_in.ended", "Agent connection refused"),
        ("agent_sign_in.only_one", "Agent operation refused"),
        ("knowledge.confirm_mismatch", "Name does not match"),
        ("knowledge.proposal_changed", "Proposal changed"),
        ("knowledge.proposal_out_of_date", "Proposal out of date"),
        ("knowledge.proposal_stale", "Proposal stale"),
        ("member.not_in_tenant", "Not in the namespace"),
        ("request.already_decided", "Already decided"),
        ("request.already_stale", "Request already stale"),
        ("request.already_withdrawn", "Already withdrawn"),
        ("request.not_decider", "Request waits on someone else"),
        ("request.preview_changed", "Preview changed"),
        ("request.relay_not_allowed", "Relay not allowed"),
        ("request.version_changed", "Request version changed"),
        ("sign_in.wrong_account", "Wrong account"),
        ("space.join_code_invalid", "Invalid join code"),
        ("space.last_owner", "Last owner"),
        ("space.name_changed", "Space name changed"),
        ("space.sponsor_not_member", "Sponsor not a member"),
    ] {
        let found = catalogs.title(&message_id(code), &Locale::ENGLISH);
        assert_eq!(found.as_deref(), Some(title), "{code}");
    }
}

/// Signs alice in from a second browser, which raises the new sign-in notice.
async fn sign_in_elsewhere(internal: SocketAddr) {
    let headers = format!(
        "Lorebay-Device: {}\r\nLorebay-Client-Address: 192.0.2.3\r\n",
        "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI"
    );
    let login = json!({"method":"password", "login":"alice", "password":"test-password"});
    let path = "/v1/me/sessions";
    let response = request_headers(internal, "POST", path, &login.to_string(), &headers).await;
    assert!(response.starts_with("HTTP/1.1 201 "), "{response}");
}

/// Waits for the notice to reach the Inbox and returns its code.
async fn first_update(internal: SocketAddr, token: &str) -> String {
    let listed = async {
        loop {
            let page = json_call(internal, ("GET", INBOX), token, Value::Null, 200).await;
            if let Some(update) = page["items"][0]["id"].as_str() {
                break update.to_owned();
            }
            sleep(Duration::from_millis(20)).await;
        }
    };
    timeout(REQUEST_TIMEOUT, listed).await.unwrap()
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

async fn moved_knowledge(internal: SocketAddr, alice: &str) -> String {
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let knowledge = format!("{spaces}/team/knowledge");
    json_call(
        internal,
        ("POST", &knowledge),
        alice,
        json!({"path":"Guide", "summary":"Team guide", "content":"Welcome"}),
        201,
    )
    .await;
    json_call(
        internal,
        ("POST", &format!("{knowledge}/Guide/move")),
        alice,
        json!({"version":1,"to":"docs/Guide"}),
        200,
    )
    .await;
    knowledge
}
