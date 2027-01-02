use std::array::from_fn;
use std::fs;
use std::path::Path;
use std::process::{Output, Stdio};

use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::time::timeout;
use uuid::Uuid;
use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
use wiremock::{Mock, ResponseTemplate};

use super::{
    CliHome, FakeServer, PASSWORD, Server, WAIT, api, assert_json_error, assert_success, body,
    create, done_body, list_items,
};

pub async fn knowledge_context() -> (Server, String) {
    let server = Server::signed_in().await;
    let space = create(&server, "Team").await;
    (server, space)
}

pub fn large_bytes(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}

pub fn write_secret_file(dir: &Path) -> String {
    let mut bytes = vec![b'a'; 1_100_000];
    bytes.extend_from_slice(b"\npassword=secret12\n");
    write_test_file(dir, ".env", &bytes)
}

pub async fn refresh_fake_limit(fake: &FakeServer, key: &str, value: Value) {
    fake.server.reset().await;
    fake.mount_metadata().await;
    let mut discovery = fake.default_discovery();
    discovery["limits"][key] = value;
    fake.mount_discovery(discovery).await;
    let mut saved = fake.credentials();
    saved["limits_fetched_at"] = json!(null);
    fake.save_credentials(&saved);
}

pub fn write_test_file(dir: &Path, name: &str, bytes: &[u8]) -> String {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path.to_str().unwrap().to_owned()
}

pub fn goal_check_args<'a>(file: &'a str, space: &'a str, json: bool) -> Vec<&'a str> {
    let mut args = vec![
        "goal",
        "check",
        "G-1",
        "C-1",
        "--pass",
        "--wording-version",
        "1",
        "--file",
        file,
        "--space",
        space,
    ];
    if json {
        args.push("--json");
    }
    args
}

pub async fn create_goal_check(server: &Server, space: &str) -> Value {
    let out = server
        .run(&[
            "goal",
            "set",
            "--space",
            space,
            "--outcome",
            "Ship",
            "--check",
            "Ok",
            "--due",
            "2099-12-05",
            "--json",
        ])
        .await;
    assert_success(&out);
    done_body(&out)
}

pub async fn create_entry(
    server: &Server,
    space: &str,
    name: &str,
    summary: &str,
    content: &str,
) -> Value {
    let output = server
        .run(&[
            "knowledge",
            "write",
            name,
            "--space",
            space,
            "--summary",
            summary,
            "--content",
            content,
            "--json",
        ])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    done_body(&output)
}

pub async fn show_entry(server: &Server, space: &str, entry: &str) -> Value {
    let output = server
        .run(&["knowledge", "show", entry, "--space", space, "--json"])
        .await;
    assert_success(&output);
    assert!(output.stderr.is_empty());
    body(&output).clone()
}

pub fn without_health_fields(mut value: Value) -> Value {
    if let Some(object) = value.as_object_mut() {
        object.remove("flags");
        object.remove("review_date");
        object.remove("can_mark");
        object.remove("linked_from");
        object.remove("agent_reads");
    }
    value
}

pub async fn content_input(home: &CliHome, arguments: &[&str], bytes: &[u8]) -> Output {
    let mut child = home.cli(arguments).stdin(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(bytes).await.unwrap();
    timeout(WAIT, child.wait_with_output())
        .await
        .unwrap()
        .unwrap()
}

fn assert_knowledge_error(output: &Output, mode: &str, code: &str) {
    let exit = match code {
        "validation.failed" | "validation.malformed" => 2,
        "not_found.generic" => 4,
        _ => 1,
    };
    assert_eq!(
        output.status.code(),
        Some(exit),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert_eq!(String::from_utf8_lossy(&output.stderr).lines().count(), 1);
    if mode == "json" {
        let error: Value = serde_json::from_slice(&output.stderr).unwrap();
        assert_eq!(error["code"], code);
        assert_eq!(error["exit_code"], output.status.code().unwrap());
        let status = match code {
            "access.role_not_allowed" => 403,
            "knowledge.path_taken" | "knowledge.version_changed" => 409,
            "validation.failed" => 422,
            "validation.malformed" => 400,
            _ => 404,
        };
        assert_eq!(error["status"], status);
    }
}

pub async fn assert_secret_refused(server: &Server, space: &str, args: &[&str]) {
    let refused = server.run(args).await;
    let code = refused.status.code().unwrap_or(1);
    assert_eq!(
        assert_json_error(&refused, code, "file.secret_found")["exit_code"],
        code
    );
    let listed = server
        .run(&["file", "list", "--space", space, "--json"])
        .await;
    assert_success(&listed);
    assert!(list_items(&listed).is_empty(), "{listed:?}");
}

#[derive(Clone, Copy)]
pub enum PersonAttachKind {
    GoalCheck,
    KnowledgeAttach,
}

pub async fn mount_upload_step(
    fake: &FakeServer,
    (up, store_id): (&str, &str),
    (qk, qv): (&str, &str),
    (status, resp): (u16, Value),
    require_bearer: bool,
) {
    let auth = format!("Bearer {}", fake.access_token);
    let mut mock = Mock::given(method("POST"))
        .and(path(up))
        .and(query_param("store", store_id))
        .and(query_param(qk, qv))
        .and(query_param_is_missing("key"));
    if require_bearer {
        mock = mock.and(header("authorization", auth.as_str()));
    }
    mock.respond_with(ResponseTemplate::new(status).set_body_json(resp))
        .up_to_n_times(1)
        .mount(&fake.server)
        .await;
}

pub async fn assert_person_upload_resumes(kind: PersonAttachKind) {
    let fake = FakeServer::start().await;
    refresh_fake_limit(&fake, "part_size", json!("8MiB")).await;
    let payload = large_bytes(9 * 1024 * 1024);
    let file = write_test_file(fake.home.directory.path(), "report.bin", &payload);
    let (start, up, expected) = mount_resume(&fake, kind, payload.len() as u64).await;
    let ka = [
        "knowledge",
        "attach",
        "K-1",
        &file,
        "--space",
        "team",
        "--json",
    ];
    let ga = goal_check_args(&file, "team", true);
    let args = if matches!(kind, PersonAttachKind::GoalCheck) {
        &ga[..]
    } else {
        &ka[..]
    };
    assert_eq!(fake.run(args).await.status.code(), Some(8));
    let second = fake.run(args).await;
    assert_success(&second);
    assert_eq!(body(&second), expected);
    verify_resumed(&fake, kind, (&start, &up), &payload).await;
}

async fn mount_resume(
    fake: &FakeServer,
    kind: PersonAttachKind,
    total: u64,
) -> (String, String, Value) {
    let [sp, rec, chk, fl, st] = from_fn(|_| Uuid::now_v7().to_string());
    let ns = format!("/api{}", api(&format!("/namespaces/{}", fake.namespace_id)));
    let (start, expected) = match kind {
        PersonAttachKind::GoalCheck => {
            let g = json!({"id": rec, "key": "G-1", "space": {"id": sp}, "terms": {"checks": [{"id": chk, "key": "C-1"}]}});
            fake.mount_json("GET", &format!("{ns}/spaces/team/goals/G-1"), 200, g)
                .await;
            (
                format!("{ns}/spaces/{sp}/goals/{rec}/checks/{chk}/findings"),
                json!({"outcome": "done", "id": Uuid::now_v7(), "say": "C-1 · Pass"}),
            )
        }
        PersonAttachKind::KnowledgeAttach => {
            let e = json!({"id": rec, "key": "K-1", "path": "Guide", "version": 2});
            fake.mount_json("GET", &format!("{ns}/spaces/team/knowledge/K-1"), 200, e)
                .await;
            (
                format!("{ns}/spaces/team/knowledge/{rec}/attach"),
                json!({"version": 3, "path": "Guide", "key": "K-1", "state": "published", "kind": "content", "summary": "S", "content": "C", "files": [{"id": fl, "name": "report.bin"}]}),
            )
        }
    };
    let up = format!("{ns}/spaces/{sp}/files/{fl}/upload");
    let url = format!("{}{up}?store={st}&key=addr-secret", fake.url);
    let ps = 8 * 1024 * 1024_u64;
    for (recvd, n) in [(0, Some(1)), (ps, None)] {
        let store = json!({"id": st, "declared_size": total, "received": recvd, "upload": url});
        let mut m = Mock::given(method("POST"))
            .and(path(&start))
            .respond_with(ResponseTemplate::new(201).set_body_json(store));
        if let Some(n) = n {
            m = m.up_to_n_times(n);
        }
        m.mount(&fake.server).await;
    }
    let tout =
        json!({"code": "server.timeout", "status": 503, "exit_code": 8, "detail": "Timed out."});
    let ps_s = ps.to_string();
    let tot_s = total.to_string();
    for (qk, qv, code, resp) in [
        ("offset", "0", 200, json!({"received": ps})),
        ("offset", &ps_s, 503, tout),
        ("offset", &ps_s, 200, json!({"received": total})),
        ("sent", &tot_s, 201, expected.clone()),
    ] {
        mount_upload_step(fake, (&up, &st), (qk, qv), (code, resp), true).await;
    }
    (start, up, expected)
}

async fn verify_resumed(
    fake: &FakeServer,
    kind: PersonAttachKind,
    (start, up): (&str, &str),
    payload: &[u8],
) {
    let ps = 8 * 1024 * 1024_usize;
    let reqs = fake.server.received_requests().await.unwrap();
    let starts: Vec<_> = reqs.iter().filter(|r| r.url.path() == start).collect();
    assert_eq!(starts.len(), 2);
    let sk = starts[0].headers.get("idempotency-key").unwrap();
    assert_eq!(sk, starts[1].headers.get("idempotency-key").unwrap());
    let b0: Value = serde_json::from_slice(&starts[0].body).unwrap();
    assert_eq!(
        b0,
        serde_json::from_slice::<Value>(&starts[1].body).unwrap()
    );
    if matches!(kind, PersonAttachKind::KnowledgeAttach) {
        assert_eq!(b0["version"], 2);
        assert_eq!(
            reqs.iter()
                .filter(|r| r.method == "GET" && r.url.path().ends_with("/knowledge/K-1"))
                .count(),
            1
        );
    }
    let q_has = |r: &wiremock::Request, p: &str| {
        r.url.path() == up && r.url.query().is_some_and(|q| q.contains(p))
    };
    assert_eq!(reqs.iter().filter(|r| q_has(r, "offset=0")).count(), 1);
    let p2: Vec<_> = reqs
        .iter()
        .filter(|r| q_has(r, &format!("offset={ps}")))
        .collect();
    assert_eq!(p2.len(), 2);
    assert_eq!(p2[1].body, payload[ps..]);
    let reps: Vec<_> = reqs.iter().filter(|r| q_has(r, "sent=")).collect();
    assert_eq!(reps.len(), 1);
    assert_ne!(reps[0].headers.get("idempotency-key").unwrap(), sk);
    assert!(reps[0].body.is_empty());
}

pub async fn assert_foreign_knowledge_id(server: &Server, space: &str) {
    use reqwest::Method;

    let browser = server
        .internal_json(
            Method::POST,
            "/v1/me/sessions",
            json!({"method":"password","login":server.username,"password":PASSWORD}),
            None,
        )
        .await;
    let token = browser["access_token"].as_str();
    let root = format!("/v1/namespaces/{}/spaces", server.username);
    server
        .internal_json(Method::POST, &root, json!({"name":"Foreign"}), token)
        .await;
    let path = format!("{root}/foreign/knowledge");
    let mut foreign = server
        .internal_json(
            Method::POST,
            &path,
            json!({"path":"guide.md","summary":"Foreign","content":"Foreign"}),
            token,
        )
        .await;
    assert_eq!(
        foreign.as_object_mut().unwrap().remove("outcome"),
        Some(json!("done"))
    );
    let id = foreign["id"].as_str().unwrap();
    for arguments in [
        vec!["knowledge", "show", id, "--space", space, "--json"],
        vec![
            "knowledge",
            "edit",
            id,
            "--space",
            space,
            "--version",
            "1",
            "--name",
            "Forbidden",
            "--json",
        ],
    ] {
        assert_knowledge_error(&server.run(&arguments).await, "json", "not_found.generic");
    }
    assert_eq!(
        without_health_fields(
            server
                .internal_json(Method::GET, &format!("{path}/{id}"), Value::Null, token)
                .await
        ),
        foreign
    );
}
