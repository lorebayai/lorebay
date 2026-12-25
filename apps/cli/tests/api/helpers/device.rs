use std::fs;
use std::path::Path;
use std::process::Output;
use std::str;
use std::time::Duration;

use reqwest::StatusCode;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;
use url::form_urlencoded;
use uuid::Uuid;

use super::{CLIENT_ID, CREDENTIALS_FILE, Server, WAIT, agents_path, assert_success, oauth};

const EXPORT_HELP: &str = "Save a space or namespace as a ZIP";

pub async fn reject_device_login(server: &Server, error: &str) -> Output {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (status, answer) = device_answer(error);
    let replies = [
        (
            "GET /v1/discovery ".to_owned(),
            "200 OK",
            json!({"bases": {"web": url.clone(), "api": format!("{url}/api"),
                "mcp": format!("{url}/mcp"), "previews": null}, "surfaces": ["web_api", "cli_sign_in", "oauth"]}),
        ),
        (
            "GET /.well-known/oauth-authorization-server/api ".to_owned(),
            "200 OK",
            json!({
                "issuer": format!("{url}/api"),
                "authorization_endpoint": format!("{url}{}", oauth("/authorize")),
                "token_endpoint": format!("{url}{}", oauth("/token")),
                "device_authorization_endpoint": format!("{url}{}", oauth("/device")),
            }),
        ),
        (
            format!("POST {} ", oauth("/device")),
            "200 OK",
            json!({
                "device_code": "failed-device-sign-in",
                "user_code": "ABCD-EFGH",
                "verification_uri": format!("{url}/sign-in/code"),
                "verification_uri_complete": format!("{url}/sign-in/code?code=ABCD-EFGH"),
                "expires_in": 900,
                "interval": 1,
            }),
        ),
        (format!("POST {} ", oauth("/token")), status, answer),
    ];
    let expected_resource = format!("{url}/api");
    let task = tokio::spawn(async move {
        for (request, status, body) in replies {
            let (socket, _) = listener.accept().await.unwrap();
            let captured = respond(socket, &request, status, body).await;
            if request.starts_with("POST /api/oauth/token ") {
                assert_resource(&captured, &expected_resource);
            }
        }
    });
    let output = server
        .run(&[
            "login",
            "--server",
            &url,
            "--device",
            "--json",
            "--no-browser",
        ])
        .await;
    timeout(WAIT, task).await.unwrap().unwrap();
    output
}

pub async fn assert_refresh_resource(server: &Server) {
    let original = server.credentials();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", listener.local_addr().unwrap());
    let mut entry = original.clone();
    entry["bases"]["api"] = json!(api);
    entry["token_endpoint"] = json!(format!("{api}/oauth/token"));
    entry["expires_at"] = json!(0);
    restore_sign_in(server, entry);
    let namespace = namespace_id(&original);
    let reply = async {
        let captured = respond_refresh(&listener).await;
        assert_resource(&captured, &api);
        assert!(captured.contains("grant_type=refresh_token"));
        let (socket, _) = listener.accept().await.unwrap();
        respond(
            socket,
            &format!("GET /api{} ", agents_path(namespace)),
            "200 OK",
            json!({"items":[], "next_cursor":null}),
        )
        .await;
    };
    let (output, ()) = timeout(WAIT, async {
        tokio::join!(server.run(&["agent", "list", "--json"]), reply)
    })
    .await
    .unwrap();
    assert_success(&output);
    restore_sign_in(server, original);
}

pub async fn assert_logout_unauthorized(server: &Server) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", listener.local_addr().unwrap());
    let mut entry = server.credentials();
    entry["bases"]["api"] = json!(api);
    entry["token_endpoint"] = json!(format!("{api}/oauth/token"));
    entry["expires_at"] = json!(0);
    restore_sign_in(server, entry);
    let reply = async {
        respond_refresh(&listener).await;
        let (socket, _) = listener.accept().await.unwrap();
        respond(
            socket,
            &format!("DELETE {} ", ["/api", "/v1/sign-in"].concat()),
            "401 Unauthorized",
            json!({
                "code":"auth.unauthorized", "exit_code":3, "status":401,
                "detail":"The sign-in has ended."
            }),
        )
        .await;
    };
    let (output, ()) = timeout(WAIT, async {
        tokio::join!(server.run(&["logout", "--json"]), reply)
    })
    .await
    .unwrap();
    assert_success(&output);
    assert_signed_out(server);
}

pub fn assert_signed_out(server: &Server) {
    let saved: Value =
        serde_json::from_slice(&fs::read(server.home().join(CREDENTIALS_FILE)).unwrap()).unwrap();
    assert!(saved["current"]["server"].is_string());
    assert_eq!(saved["sign_ins"], json!([]));
}

pub fn expected_device_name() -> String {
    let host = whoami::hostname().unwrap_or_default();
    let host = host.trim();
    if host.is_empty()
        || host
            .chars()
            .any(|ch| ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}'))
    {
        return "Command line on an unnamed computer".to_owned();
    }
    let bounded: String = host.chars().take(100).collect();
    bounded.trim_end().to_owned()
}

pub async fn assert_write_retries(server: &Server) {
    let original = server.credentials();
    let namespace = namespace_id(&original);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut saved = original.clone();
    saved["bases"]["api"] = json!(format!("http://{}/api", listener.local_addr().unwrap()));
    let path = server.home().join(CREDENTIALS_FILE);
    let mut document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["current"]["server"] = saved["bases"]["api"].clone();
    document["sign_ins"][0] = saved;
    fs::write(&path, document.to_string()).unwrap();
    let mut first_key = None;
    for (status, body, exit) in [
        (
            "503 Service Unavailable",
            json!({"code":"server.unavailable", "detail":"Retry this write.", "exit_code":8}),
            8,
        ),
        ("204 No Content", Value::Null, 0),
    ] {
        let reply = async {
            let (socket, _) = listener.accept().await.unwrap();
            respond(
                socket,
                &format!("POST /api{}/Retry/disconnect ", agents_path(namespace)),
                status,
                body,
            )
            .await
        };
        let (output, request) = tokio::join!(
            server.run(&["agent", "disconnect", "Retry", "--yes", "--json"]),
            reply
        );
        assert_eq!(output.status.code(), Some(exit));
        let key = request
            .lines()
            .find_map(|line| {
                line.split_once(':')
                    .filter(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                    .map(|(_, value)| value.trim().to_owned())
            })
            .unwrap();
        assert_eq!(Uuid::parse_str(&key).unwrap().get_version_num(), 7);
        if let Some(previous) = &first_key {
            assert_eq!(previous, &key);
        } else {
            first_key = Some(key);
        }
        let saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(
            saved["sign_ins"][0]["pending"].as_array().unwrap().len(),
            usize::from(exit == 8)
        );
    }
    assert_newer_write_survives(server, &listener).await;
    assert_write_timeout(server, &listener).await;
    assert_fresh_write_retries(server, &listener).await;
    restore_sign_in(server, original);
}

async fn assert_fresh_write_retries(server: &Server, listener: &TcpListener) {
    let mut entry = server.credentials();
    entry["access_token"] = json!("confirmation-access");
    entry["refresh_token"] = json!("confirmation-refresh");
    entry["token_endpoint"] = json!(format!(
        "{}/oauth/token",
        entry["bases"]["api"].as_str().unwrap()
    ));
    let (opener, _) = server.browser_opener();
    for (state, exit) in [
        ("confirmed", 0),
        ("confirmed", 5),
        ("declined", 1),
        ("lapsed", 1),
    ] {
        restore_sign_in(server, entry.clone());
        let child = server
            .cli(&["agent", "disconnect", "Retry", "--yes", "--json"])
            .env("BROWSER", &opener)
            .spawn()
            .unwrap();
        let output = timeout(WAIT, async {
            serve_fresh_write(listener, &server.url, namespace_id(&entry), state, exit).await;
            tokio::select! {
                output = child.wait_with_output() => output.unwrap(),
                _ = listener.accept() => panic!("The CLI sent an extra request after confirmation ended."),
            }
        })
        .await
        .unwrap();
        assert_eq!(output.status.code(), Some(exit));
        let stderr = str::from_utf8(&output.stderr).unwrap();
        assert!(!stderr.contains("fixture-challenge"));
        assert!(
            !str::from_utf8(&output.stdout)
                .unwrap()
                .contains("fixture-challenge")
        );
        if exit != 0 {
            let error: Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
            if exit == 5 {
                assert_eq!(error["code"], "session.fresh_sign_in_required");
                assert_eq!(
                    error["detail"],
                    "Sign in again for <redacted>. Another command replaced this confirmation. Run the command again."
                );
                assert!(error.get("challenge").is_none());
            } else {
                assert_eq!(error["code"], "cli.not_confirmed");
            }
        }
        assert_eq!(server.credentials()["id"], entry["id"]);
    }
}

async fn serve_fresh_write(
    listener: &TcpListener,
    web: &str,
    namespace: &str,
    state: &str,
    exit: i32,
) {
    let command = format!("POST /api{}/Retry/disconnect ", agents_path(namespace));
    let denied = fresh_refusal("fixture-challenge-first");
    let original = respond(
        listener.accept().await.unwrap().0,
        &command,
        "403 Forbidden",
        denied,
    )
    .await;
    assert_eq!(
        request_header(&original, "authorization"),
        "Bearer confirmation-access"
    );
    let id = serve_step_start(listener, web).await;
    let poll = format!("GET /api/v1/me/cli-steps/{id} ");
    let mut bearer = "Bearer confirmation-access";
    if exit == 0 {
        refresh_confirmation(listener, &poll, bearer).await;
        bearer = "Bearer refreshed-access";
    }
    let polled = respond(
        listener.accept().await.unwrap().0,
        &poll,
        "200 OK",
        json!({"state":state}),
    )
    .await;
    assert_eq!(request_header(&polled, "authorization"), bearer);
    if state == "confirmed" {
        if exit == 5 {
            refresh_confirmation(listener, &command, bearer).await;
            bearer = "Bearer refreshed-access";
        }
        let (status, body) = if exit == 5 {
            let mut problem = fresh_refusal("fixture-challenge-second");
            problem["suggestion"] =
                json!("Another command replaced this confirmation. Run the command again.");
            ("403 Forbidden", problem)
        } else {
            ("204 No Content", Value::Null)
        };
        let resent = respond(listener.accept().await.unwrap().0, &command, status, body).await;
        assert_eq!(request_header(&resent, "authorization"), bearer);
        let key = request_header(&original, "idempotency-key");
        assert_eq!(Uuid::parse_str(key).unwrap().get_version_num(), 7);
        assert_eq!(request_header(&resent, "idempotency-key"), key);
        assert_eq!(request_body(&original), json!({"confirm":true}));
        assert_eq!(request_body(&resent), request_body(&original));
    }
}

async fn serve_step_start(listener: &TcpListener, web: &str) -> Uuid {
    let id = Uuid::now_v7();
    let started = respond(
        listener.accept().await.unwrap().0,
        "POST /api/v1/me/cli-steps ",
        "200 OK",
        json!({
            "id": id, "user_code": "4KQ-7XM", "verification_uri": format!("{web}/sign-in/code"),
            "verification_uri_complete": format!("{web}/sign-in/code?code=4KQ-7XM"),
            "interval": 1, "expires_in": 10,
        }),
    )
    .await;
    assert_eq!(
        request_header(&started, "authorization"),
        "Bearer confirmation-access"
    );
    assert_eq!(
        request_body(&started),
        json!({"challenge":"fixture-challenge-first"})
    );
    id
}

async fn refresh_confirmation(listener: &TcpListener, path: &str, bearer: &str) {
    let expired = respond(
        listener.accept().await.unwrap().0,
        path,
        "401 Unauthorized",
        json!({"code":"auth.unauthorized","status":401,"exit_code":3,"detail":"The access token has expired."}),
    )
    .await;
    assert_eq!(request_header(&expired, "authorization"), bearer);
    let refresh = respond_refresh(listener).await;
    let form = refresh.split_once("\r\n\r\n").unwrap().1;
    assert!(
        form_urlencoded::parse(form.as_bytes())
            .any(|(key, value)| { key == "refresh_token" && value == "confirmation-refresh" })
    );
}

fn fresh_refusal(challenge: &str) -> Value {
    json!({
        "code": "session.fresh_sign_in_required", "status": 403, "exit_code": 5,
        "detail": format!("Sign in again for {challenge}."), "challenge": challenge,
    })
}

fn request_header<'a>(request: &'a str, header: &str) -> &'a str {
    request
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case(header))
        .unwrap()
        .1
        .trim()
}

fn request_body(request: &str) -> Value {
    serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap()
}

pub async fn assert_ok_destination_outside_bases(server: &Server) {
    let original = server.credentials();
    let asked = format!(
        "POST /api{}/Pending/ok ",
        agents_path(namespace_id(&original))
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut saved = original.clone();
    saved["bases"]["api"] = json!(format!("http://{}/api", listener.local_addr().unwrap()));
    let path = server.home().join(CREDENTIALS_FILE);
    let mut document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["current"]["server"] = saved["bases"]["api"].clone();
    document["sign_ins"][0] = saved;
    fs::write(&path, document.to_string()).unwrap();
    let (opener, marker) = server.browser_opener();
    let waiting = json!({
        "outcome": "waiting", "waiting_on": "lead",
        "destination": "https://evil.example/inbox?namespace=team",
        "request_id": Uuid::now_v7(), "key": "R-1", "space": "team", "agent": "Pending",
    });
    for no_wait in [true, false] {
        let reply = async {
            let (socket, _) = listener.accept().await.unwrap();
            respond(socket, &asked, "202 Accepted", waiting.clone()).await;
        };
        let mut command = if no_wait {
            server.cli(&["agent", "ok", "Pending", "--no-wait", "--json"])
        } else {
            let mut command = server.cli(&["agent", "ok", "Pending", "--json"]);
            command.env("BROWSER", &opener);
            command
        };
        let (output, ()) = tokio::join!(
            async { timeout(WAIT, command.output()).await.unwrap().unwrap() },
            reply
        );
        assert_eq!(output.status.code(), Some(8));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], "cli.connection");
        assert!(!marker.exists());
        assert!(
            timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
    }
    restore_sign_in(server, original);
}

pub async fn assert_namespace_refusals(server: &Server) {
    let path = server.home().join(CREDENTIALS_FILE);
    let original = fs::read(&path).unwrap();
    let mut saved: Value = serde_json::from_slice(&original).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/api", listener.local_addr().unwrap());
    saved["current"] = json!({"server": api, "namespace": null});
    for entry in saved["sign_ins"].as_array_mut().unwrap() {
        entry["bases"]["api"] = json!(api);
    }
    fs::write(&path, saved.to_string()).unwrap();
    let ambiguous = server.run(&["agent", "list", "--json"]).await;
    assert_eq!(ambiguous.status.code(), Some(2));
    let error: Value = serde_json::from_slice(&ambiguous.stderr).unwrap();
    assert_eq!(error["code"], "cli.usage");
    assert!(error["detail"].as_str().unwrap().contains("team"));
    assert!(error["detail"].as_str().unwrap().contains("other"));
    let status = server.run(&["status", "--json"]).await;
    assert_eq!(status.status.code(), Some(2));
    let refused: Value = serde_json::from_slice(&status.stderr).unwrap();
    assert_eq!(refused, error);
    assert_audit_surface(server, &path, &mut saved).await;
    for entry in saved["sign_ins"].as_array_mut().unwrap() {
        entry["surfaces"] = json!([]);
    }
    fs::write(&path, saved.to_string()).unwrap();
    for command in [
        vec!["agent", "list"],
        vec!["agent", "disconnect", "Unknown", "--yes"],
    ] {
        let mut arguments = command;
        arguments.extend(["--namespace", "team", "--json"]);
        let refused = server.run(&arguments).await;
        assert_eq!(refused.status.code(), Some(7));
        let error: Value = serde_json::from_slice(&refused.stderr).unwrap();
        assert_eq!(error["exit_code"], 7);
        assert_eq!(
            error["detail"],
            "This Lorebay server doesn't support `agent`."
        );
    }
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(!String::from_utf8_lossy(&help.stdout).contains("Manage your agents"));
    assert!(!String::from_utf8_lossy(&help.stdout).contains(EXPORT_HELP));
    assert!(
        timeout(Duration::from_millis(100), listener.accept())
            .await
            .is_err()
    );
    fs::write(path, original).unwrap();
}

async fn assert_audit_surface(server: &Server, path: &Path, saved: &mut Value) {
    for entry in saved["sign_ins"].as_array_mut().unwrap() {
        entry["surfaces"] = json!(["web_api", "audit_log"]);
    }
    fs::write(path, saved.to_string()).unwrap();
    let help = server.run(&["--help"]).await;
    assert_success(&help);
    assert!(String::from_utf8_lossy(&help.stdout).contains("Read and export"));
    for entry in saved["sign_ins"].as_array_mut().unwrap() {
        entry["surfaces"] = json!(["web_api", "cli_sign_in", "oauth"]);
    }
    fs::write(path, saved.to_string()).unwrap();
    for args in [
        vec!["audit", "list", "--namespace", "team", "--json"],
        vec!["audit", "list", "--csv", "--namespace", "team"],
    ] {
        let refused = server.run(&args).await;
        assert_eq!(refused.status.code(), Some(7));
        assert!(refused.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&refused.stderr)
                .contains("This Lorebay server doesn't support `audit`.")
        );
    }
    let help = server.run(&["--help"]).await;
    assert!(!String::from_utf8_lossy(&help.stdout).contains("Read and export"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("Manage your agents"));
    assert!(String::from_utf8_lossy(&help.stdout).contains(EXPORT_HELP));
}

pub fn add_namespace(server: &Server) -> Value {
    let mut other = server.credentials();
    other["id"] = json!(Uuid::now_v7());
    other["namespace"] = json!("other");
    other["namespace_id"] = json!(Uuid::now_v7());
    other["pending"] = json!([{"command":["other write"], "input_digest":null, "key":Uuid::now_v7(), "created_at":0}]);
    let path = server.home().join(CREDENTIALS_FILE);
    let mut document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["sign_ins"]
        .as_array_mut()
        .unwrap()
        .push(other.clone());
    fs::write(&path, document.to_string()).unwrap();
    other
}

pub async fn assert_ended_sign_in(server: &Server, original: Value) {
    for code in ["cli_sign_in.ended", "caller.account_deleted"] {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut entry = original.clone();
        entry["bases"]["api"] = json!(format!("http://{}/api", listener.local_addr().unwrap()));
        entry["pending"] = json!([{"command":["pending write"], "input_digest":null, "key":Uuid::now_v7(), "created_at":0}]);
        let path = server.home().join(CREDENTIALS_FILE);
        fs::write(
            &path,
            json!({"current": {"server": entry["bases"]["api"], "namespace": entry["namespace_id"]},
                "sign_ins":[entry]})
            .to_string(),
        )
        .unwrap();
        let other = add_namespace(server);
        let problem = json!({"code":code, "exit_code":3, "status":401,
            "detail":"This sign-in has ended.", "errors":[{"field":"caller", "detail":"Sign in again."}]});
        let reply = async {
            let (socket, _) = listener.accept().await.unwrap();
            respond(
                socket,
                &format!("GET /api{} ", agents_path(namespace_id(&original))),
                "401 Unauthorized",
                problem.clone(),
            )
            .await
        };
        let (output, _) = tokio::join!(
            server.run(&["agent", "list", "--namespace", "team", "--json"]),
            reply
        );
        assert_eq!(output.status.code(), Some(3));
        assert!(output.stdout.is_empty());
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        let mut expected = problem.clone();
        expected["detail"] = json!(format!(
            "This sign-in has ended. {}",
            how_to_choose("other")
        ));
        assert_eq!(error, expected);
        assert!(
            timeout(Duration::from_millis(100), listener.accept())
                .await
                .is_err()
        );
        let remaining: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert!(
            remaining["sign_ins"] == json!([other]),
            "Other saved sign-in changed."
        );
    }
    fs::remove_file(server.home().join(CREDENTIALS_FILE)).unwrap();
}

pub async fn assert_server_sign_in_ended(server: &Server, saved: &Value) {
    assert_eq!(
        server
            .client
            .get(format!("{}/api{}", server.url, agents_path("team")))
            .bearer_auth(saved["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        server
            .client
            .post(format!("{}{}", server.url, oauth("/token")))
            .form(&[
                ("grant_type", "refresh_token"),
                ("client_id", CLIENT_ID),
                ("refresh_token", saved["refresh_token"].as_str().unwrap())
            ])
            .send()
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
}

fn namespace_id(entry: &Value) -> &str {
    entry["namespace_id"].as_str().unwrap()
}

pub fn how_to_choose(slugs: &str) -> String {
    format!(
        "Signed in to: {slugs}. Choose one with --namespace <namespace>, or for later commands \
         too with `lorebay space use <namespace>/<space>`."
    )
}

fn device_answer(error: &str) -> (&'static str, Value) {
    if !error.starts_with("namespace_") {
        return ("400 Bad Request", json!({"error": error}));
    }
    let mut tokens = json!({"access_token":"unused-access", "refresh_token":"unused-refresh",
        "token_type":"Bearer", "expires_in":900, "namespace":"team",
        "namespace_id":"0190a1b2-0000-7000-8000-000000000000"});
    if let Some(field) = error.strip_suffix("_empty") {
        tokens[field] = json!("");
    }
    if let Some(field) = error.strip_suffix("_missing") {
        tokens.as_object_mut().unwrap().remove(field);
    }
    ("200 OK", tokens)
}

async fn respond(socket: TcpStream, request: &str, status: &str, body: Value) -> String {
    let mut socket = BufReader::new(socket);
    let captured = read_request(&mut socket).await;
    assert!(
        captured.starts_with(request),
        "Unexpected request: {captured}"
    );
    let body = body.to_string();
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket
        .get_mut()
        .write_all(response.as_bytes())
        .await
        .unwrap();
    captured
}

async fn read_request(socket: &mut BufReader<TcpStream>) -> String {
    let mut line = String::new();
    let mut captured = String::new();
    let mut length = 0;
    loop {
        line.clear();
        assert!(socket.read_line(&mut line).await.unwrap() > 0);
        captured.push_str(&line);
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse::<usize>().unwrap();
        }
    }
    let mut body = vec![0; length];
    socket.read_exact(&mut body).await.unwrap();
    captured.push_str(str::from_utf8(&body).unwrap());
    captured
}

fn assert_resource(request: &str, expected: &str) {
    let body = request.split("\r\n\r\n").nth(1).unwrap();
    let form: Vec<_> = form_urlencoded::parse(body.as_bytes()).collect();
    assert!(
        form.iter()
            .any(|(key, value)| key == "resource" && value == expected)
    );
}

async fn assert_newer_write_survives(server: &Server, listener: &TcpListener) {
    let child = server
        .cli(&["agent", "disconnect", "Retry", "--yes", "--json"])
        .spawn()
        .unwrap();
    let (socket, _) = listener.accept().await.unwrap();
    let mut socket = BufReader::new(socket);
    let captured = read_request(&mut socket).await;
    assert!(captured.contains("idempotency-key:"));
    let path = server.home().join(CREDENTIALS_FILE);
    let mut saved: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let newer = Uuid::now_v7().to_string();
    saved["sign_ins"][0]["pending"][0]["key"] = json!(newer);
    fs::write(&path, saved.to_string()).unwrap();
    socket
        .get_mut()
        .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
        .await
        .unwrap();
    drop(socket);
    assert_success(
        &timeout(WAIT, child.wait_with_output())
            .await
            .unwrap()
            .unwrap(),
    );
    let saved: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(saved["sign_ins"][0]["pending"][0]["key"], newer);
}

async fn assert_write_timeout(server: &Server, listener: &TcpListener) {
    let child = server
        .cli(&["agent", "disconnect", "Retry", "--yes", "--json"])
        .spawn()
        .unwrap();
    let (socket, _) = listener.accept().await.unwrap();
    let mut socket = BufReader::new(socket);
    read_request(&mut socket).await;
    let output = timeout(Duration::from_secs(45), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(output.status.code(), Some(8));
    let error: Value = serde_json::from_slice(&output.stderr).unwrap();
    assert_eq!(error["code"], "cli.connection");
    assert_eq!(error["exit_code"], 8);
    assert_eq!(error["detail"], "The request to 127.0.0.1 timed out.");
    assert!(output.stdout.is_empty());
    let saved: Value =
        serde_json::from_slice(&fs::read(server.home().join(CREDENTIALS_FILE)).unwrap()).unwrap();
    assert_eq!(saved["sign_ins"][0]["pending"].as_array().unwrap().len(), 1);
}

fn restore_sign_in(server: &Server, original: Value) {
    let path = server.home().join(CREDENTIALS_FILE);
    let mut document: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    document["current"]["server"] = original["bases"]["api"].clone();
    document["sign_ins"][0] = original;
    fs::write(path, document.to_string()).unwrap();
}

async fn respond_refresh(listener: &TcpListener) -> String {
    let (socket, _) = listener.accept().await.unwrap();
    respond(
        socket,
        "POST /api/oauth/token ",
        "200 OK",
        json!({
            "access_token":"refreshed-access", "refresh_token":"refreshed-token",
            "token_type":"Bearer", "expires_in":900
        }),
    )
    .await
}
