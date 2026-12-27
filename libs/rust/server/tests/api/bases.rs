use std::str::from_utf8;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use hyper_util::client::legacy::Client;
use hyper_util::rt::TokioExecutor;
use lorebay_server::{Server, ServerConfig};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tower::ServiceExt;
use url::Url;

use crate::helpers::{Fixture, sign_in_config, users_file_builder, write_users_file};
use crate::release::{CORE_SURFACES, DEFAULT_OFF_SURFACES};
use crate::web_proxy::serve;

type Reply = (StatusCode, HeaderMap, Bytes);

#[tokio::test]
async fn same_paths_under_one_two_and_three_hosts() {
    for bases in [
        json!({"web":"http://127.0.0.1"}),
        json!({"web":"http://127.0.0.1", "api":"https://127.0.0.2/v2", "mcp":"https://127.0.0.2/agents"}),
        json!({"web":"http://127.0.0.1", "api":"http://127.0.0.1:9/", "mcp":"http://127.0.0.1:10/agents", "previews":"http://127.0.0.1:11"}),
        json!({"web":"http://[::1]:9", "api":"http://[::1]:10/v2", "mcp":"http://[::1]:11"}),
    ] {
        let mut fixture = Fixture::new().await;
        fixture.config.users_file = Some(write_users_file(
            fixture.directory.path(),
            "release-users.json",
            &["alice"],
        ));
        let (upstream_url, upstream, mut calls) = recording_upstream().await;
        let config = origin_config(&fixture, &bases, &upstream_url);
        let web = Url::parse(bases["web"].as_str().unwrap()).unwrap();
        let api = Url::parse(
            &bases["api"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}/api", web.origin().ascii_serialization())),
        )
        .unwrap();
        let mcp = Url::parse(
            &bases["mcp"]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{}/mcp", web.origin().ascii_serialization())),
        )
        .unwrap();
        let previews = bases["previews"]
            .as_str()
            .map(|base| Url::parse(base).unwrap());
        let token = sign_in_config(config.clone(), "alice").await.unwrap();
        let router = users_file_builder(config).build().await.unwrap();
        assert_host_dispatch(&router, &[web.clone(), api.clone(), mcp.clone()]).await;
        assert!(calls.try_recv().is_err());
        assert_topology(
            router,
            &token,
            &[web, api, mcp],
            previews.as_ref(),
            &mut calls,
        )
        .await;
        upstream.abort();
        fixture.close().await;
    }
}

async fn assert_host_dispatch(router: &Router, bases: &[Url; 3]) {
    let [web, api, mcp] = bases;
    let single = web.origin() == api.origin() && web.origin() == mcp.origin();
    let known = format!(
        "{}:{}",
        web.host_str().unwrap(),
        web.port_or_known_default().unwrap()
    );
    for hosts in [
        &[][..],
        &["unknown.invalid"],
        &["127.0.0.1:invalid"],
        &["user@127.0.0.1"],
        &["127.0.0.1:+80"],
        &["[::1]suffix:9"],
        &["[::1]:+9"],
        &["127.0.0.1:"],
        &["127.0.0.1:65536"],
        &[known.as_str(), "unknown.invalid"],
        &["unknown.invalid", known.as_str()],
    ] {
        let status = if single { 200 } else { 404 };
        let path = if hosts.len() == 2 && !single {
            "/apiary".to_owned()
        } else {
            format!(
                "/.well-known/oauth-authorization-server{}",
                api.path().trim_end_matches('/')
            )
        };
        let mut request = Request::get(path);
        for host in hosts {
            request = request.header("host", *host);
        }
        let response = router
            .clone()
            .oneshot(request.body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        if status == 404 {
            assert_eq!(
                response.headers()["content-type"],
                "application/problem+json"
            );
            let body = to_bytes(response.into_body(), 65536).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<Value>(&body).unwrap(),
                json!({
                    "type":"about:blank", "title":"Not found", "status":404,
                    "code":"not_found.generic", "exit_code":4,
                    "detail":"This route doesn't exist."
                })
            );
        }
    }
}

async fn assert_topology(
    router: Router,
    token: &str,
    bases: &[Url; 3],
    previews: Option<&Url>,
    calls: &mut mpsc::UnboundedReceiver<()>,
) {
    let (public, serving) = serve(router).await;
    let call = caller(public);
    let team_id = assert_api_and_mcp(bases, token, &call).await;
    assert!(calls.try_recv().is_err());
    assert_metadata_mirrors(bases, &team_id, &call).await;
    if let Some(previews) = previews {
        assert_preview_isolation(bases, previews, token, &team_id, &call).await;
    }
    assert!(calls.try_recv().is_err());
    assert_web_fallback(&bases[0], &call, calls).await;
    serving.abort();
}

#[tokio::test]
async fn split_scheme_host_does_not_match_https_api_route() {
    let fixture = Fixture::new().await;
    let (upstream_url, upstream, mut calls) = recording_upstream().await;
    let bases = json!({
        "web": "http://127.0.0.1",
        "api": "https://127.0.0.1/v2",
        "mcp": "https://127.0.0.1/mcp"
    });
    let router = Server::builder(origin_config(&fixture, &bases, &upstream_url))
        .build()
        .await
        .unwrap();
    let response = router
        .oneshot(
            Request::get("/.well-known/oauth-authorization-server/v2")
                .header("host", "127.0.0.1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    let body = to_bytes(response.into_body(), 65536).await.unwrap();
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["code"],
        "not_found.generic"
    );
    assert!(calls.try_recv().is_err());
    upstream.abort();
    fixture.close().await;
}

async fn assert_api_and_mcp(
    bases: &[Url; 3],
    token: &str,
    call: &impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply,
) -> String {
    let [_, api, mcp] = bases;
    let api_host = format!(
        "{}:{}",
        api.host_str().unwrap(),
        api.port_or_known_default().unwrap()
    );
    let api_path = api.path().trim_end_matches('/');
    let (status, _, body) = call(
        "GET",
        &format!("{api_path}/v1/namespaces/team/people"),
        &api_host,
        Some(token),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200);
    assert_eq!(
        serde_json::from_slice::<Value>(&body).unwrap()["items"][0]["username"],
        "alice"
    );
    let missing = call(
        "GET",
        &format!("{api_path}/missing"),
        &api_host,
        None,
        Value::Null,
    )
    .await;
    assert_eq!(missing.0, 404);
    assert_eq!(
        serde_json::from_slice::<Value>(&missing.2).unwrap()["code"],
        "not_found.generic"
    );
    let (status, _, body) = call(
        "GET",
        &format!("{api_path}/v1/namespaces/team"),
        &api_host,
        Some(token),
        Value::Null,
    )
    .await;
    assert_eq!(status, 200);
    let team_id = serde_json::from_slice::<Value>(&body).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_mcp_endpoint(mcp, &team_id, call).await;
    team_id
}

async fn assert_metadata_mirrors(
    bases: &[Url; 3],
    team_id: &str,
    call: &impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply,
) {
    let [web, api, mcp] = bases;
    let issuer = api.as_str().trim_end_matches('/');
    let resource = format!("{}/team/{team_id}", mcp.as_str().trim_end_matches('/'));
    let as_path = format!(
        "/.well-known/oauth-authorization-server{}",
        api.path().trim_end_matches('/')
    );
    let pr_path = format!(
        "/.well-known/oauth-protected-resource{}/team/{team_id}",
        mcp.path().trim_end_matches('/')
    );
    let mut canonical = None;
    for base in bases {
        let host = if base.host_str() == Some("[::1]") {
            format!(
                "[0:0:0:0:0:0:0:1]:{}",
                base.port_or_known_default().unwrap()
            )
        } else if base.port().is_none() {
            format!(
                "{}:{}",
                base.authority(),
                base.port_or_known_default().unwrap()
            )
        } else {
            base.authority().to_owned()
        };
        let (status, _, body) = call("GET", &as_path, &host, None, Value::Null).await;
        assert_eq!(status, 200, "{host}: {as_path}");
        let metadata: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(metadata["issuer"], issuer);
        assert_eq!(
            metadata["authorization_endpoint"],
            format!("{}/oauth/authorize", web.as_str().trim_end_matches('/'))
        );
        for (field, path) in [
            ("token_endpoint", "token"),
            ("registration_endpoint", "register"),
            ("device_authorization_endpoint", "device"),
        ] {
            assert_eq!(metadata[field], format!("{issuer}/oauth/{path}"));
        }
        if let Some(expected) = &canonical {
            assert_eq!(&metadata, expected);
        } else {
            canonical = Some(metadata);
        }
        let (status, _, body) = call("GET", &pr_path, &host, Some("bad"), Value::Null).await;
        assert_eq!(status, 200);
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"resource":resource,"authorization_servers":[issuer],"bearer_methods_supported":["header"]})
        );
    }
}

async fn assert_web_fallback(
    web: &Url,
    call: &impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply,
    calls: &mut mpsc::UnboundedReceiver<()>,
) {
    let host = format!(
        "{}:{}",
        web.host_str().unwrap(),
        web.port_or_known_default().unwrap()
    );
    for neighbor in ["/apiary", "/v2ary"] {
        let response = call(
            "GET",
            &format!("{}{neighbor}", web.path().trim_end_matches('/')),
            &host,
            None,
            Value::Null,
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(response.2, "web");
        calls.try_recv().unwrap();
    }
}

async fn assert_preview_isolation(
    bases: &[Url; 3],
    previews: &Url,
    token: &str,
    team_id: &str,
    call: &impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply,
) {
    for (method, path, bearer) in [
        (
            "GET",
            format!(
                "/.well-known/oauth-authorization-server{}",
                bases[1].path().trim_end_matches('/')
            ),
            None,
        ),
        (
            "GET",
            format!(
                "/.well-known/oauth-protected-resource{}/team/{team_id}",
                bases[2].path().trim_end_matches('/')
            ),
            None,
        ),
        (
            "GET",
            format!(
                "{}/v1/namespaces/team/people",
                bases[1].path().trim_end_matches('/')
            ),
            Some(token),
        ),
        (
            "POST",
            format!("{}/team/{team_id}", bases[2].path().trim_end_matches('/')),
            None,
        ),
    ] {
        let (status, headers, body) =
            call(method, &path, previews.authority(), bearer, Value::Null).await;
        assert_eq!(status, 404);
        assert_eq!(headers["content-type"], "application/problem+json");
        assert_eq!(
            serde_json::from_slice::<Value>(&body).unwrap(),
            json!({"type":"about:blank", "title":"Not found", "status":404, "code":"not_found.generic", "detail":"The path doesn't exist or you don't have access.", "exit_code":4})
        );
    }
}

async fn assert_mcp_endpoint(
    mcp: &Url,
    team_id: &str,
    call: &impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply,
) {
    let host = format!(
        "{}:{}",
        mcp.host_str().unwrap(),
        mcp.port_or_known_default().unwrap()
    );
    let path = format!("{}/team/{team_id}", mcp.path().trim_end_matches('/'));
    let (status, headers, _) = call("POST", &path, &host, None, Value::Null).await;
    assert_eq!(status, 401);
    assert_eq!(
        headers["www-authenticate"],
        format!(
            "Bearer resource_metadata=\"{}/.well-known/oauth-protected-resource{}\"",
            mcp.origin().ascii_serialization(),
            path
        )
    );
}

async fn recording_upstream() -> (String, JoinHandle<()>, mpsc::UnboundedReceiver<()>) {
    let (observed, calls) = mpsc::unbounded_channel();
    let (url, serving) = serve(Router::new().fallback(move || {
        observed.send(()).unwrap();
        async { "web" }
    }))
    .await;
    (url, serving, calls)
}

fn origin_config(fixture: &Fixture, bases: &Value, upstream: &str) -> ServerConfig {
    let mut config: ServerConfig =
        serde_json::from_value(json!({"bases":bases, "web_process_url":upstream})).unwrap();
    config.identity.hash_key = fixture.config.identity.hash_key.clone();
    config.database_url = fixture.config.database_url.clone();
    config.data_directory = fixture.directory.path().to_owned();
    config.users_file = fixture.config.users_file.clone();
    config
}

fn caller(public: String) -> impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply {
    let client = Client::builder(TokioExecutor::new()).build_http::<Body>();
    async move |method: &str, path: &str, host: &str, token: Option<&str>, body: Value| {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("{public}{path}"))
            .header("host", host)
            .header("content-type", "application/json")
            .header("forwarded", "host=unknown.invalid")
            .header("x-forwarded-host", "unknown.invalid");
        if let Some(token) = token {
            request = request.header("authorization", format!("Bearer {token}"));
        }
        let response = client
            .request(request.body(Body::from(body.to_string())).unwrap())
            .await
            .unwrap();
        let (parts, body) = response.into_parts();
        (
            parts.status,
            parts.headers,
            to_bytes(Body::new(body), 65536).await.unwrap(),
        )
    }
}

#[tokio::test]
async fn discovery_from_any_base_names_the_others() {
    for bases in [
        json!({}),
        json!({"web":"https://lorebay.test", "api":"https://api.lorebay.test", "mcp":"https://mcp.lorebay.test"}),
        json!({"web":"https://lorebay.test", "api":"https://api.lorebay.test", "mcp":"https://mcp.lorebay.test", "previews":"https://previews.lorebay.test"}),
    ] {
        let fixture = Fixture::new().await;
        let (upstream_url, upstream, mut calls) = recording_upstream().await;
        let router = Server::builder(origin_config(&fixture, &bases, &upstream_url))
            .build()
            .await
            .unwrap();
        let (public, serving) = serve(router).await;
        let call = caller(public);
        let web = bases["web"].as_str().unwrap_or("http://127.0.0.1:8080");
        let api = bases["api"].as_str().unwrap_or("http://127.0.0.1:8080/api");
        let mcp = bases["mcp"].as_str().unwrap_or("http://127.0.0.1:8080/mcp");
        let expected =
            default_discovery(json!({"web":web,"api":api,"mcp":mcp,"previews":bases["previews"]}));
        let mut canonical = None;
        let api_discovery = api_path(&bases, "/v1/discovery");
        for (base, path) in [
            (web, "/v1/discovery"),
            (api, "/v1/discovery"),
            (mcp, "/v1/discovery"),
            (api, api_discovery),
        ] {
            let host = Url::parse(base).unwrap().authority().to_owned();
            for bearer in [None, Some("bad")] {
                let (status, headers, body) = call("GET", path, &host, bearer, Value::Null).await;
                assert_eq!(status, 200, "{host}{path}");
                assert_eq!(headers["content-type"], "application/json");
                let mut discovery: Value = serde_json::from_slice(&body).unwrap();
                discovery["surfaces"]
                    .as_array_mut()
                    .unwrap()
                    .sort_unstable_by(|left, right| left.as_str().cmp(&right.as_str()));
                assert_eq!(discovery, expected);
                assert_eq!(&body, canonical.get_or_insert_with(|| body.clone()));
            }
        }
        assert_preview_absent(&bases, "/v1/discovery", &call).await;
        assert!(calls.try_recv().is_err());
        serving.abort();
        upstream.abort();
        fixture.close().await;
    }
}

#[tokio::test]
async fn skill_from_any_base_answers_without_credentials() {
    for bases in [
        json!({}),
        json!({"web":"https://lorebay.test", "api":"https://api.lorebay.test", "mcp":"https://mcp.lorebay.test"}),
        json!({"web":"https://lorebay.test", "api":"https://api.lorebay.test", "mcp":"https://mcp.lorebay.test", "previews":"https://previews.lorebay.test"}),
    ] {
        let fixture = Fixture::new().await;
        let (upstream_url, upstream, mut calls) = recording_upstream().await;
        let router = Server::builder(origin_config(&fixture, &bases, &upstream_url))
            .build()
            .await
            .unwrap();
        let (public, serving) = serve(router).await;
        let call = caller(public);
        let web = bases["web"].as_str().unwrap_or("http://127.0.0.1:8080");
        let api = bases["api"].as_str().unwrap_or("http://127.0.0.1:8080/api");
        let mcp = bases["mcp"].as_str().unwrap_or("http://127.0.0.1:8080/mcp");
        let mut canonical = None;
        let api_skill = api_path(&bases, "/v1/skill");
        for (base, path) in [
            (web, "/v1/skill"),
            (api, "/v1/skill"),
            (mcp, "/v1/skill"),
            (api, api_skill),
        ] {
            let host = Url::parse(base).unwrap().authority().to_owned();
            for bearer in [None, Some("bad")] {
                let (status, headers, body) = call("GET", path, &host, bearer, Value::Null).await;
                assert_eq!(status, 200, "{host}{path}");
                assert_eq!(headers["content-type"], "text/markdown; charset=utf-8");
                let text = from_utf8(&body).unwrap();
                assert!(text.starts_with("---\nname: lorebay\n"), "{host}{path}");
                assert_eq!(&body, canonical.get_or_insert_with(|| body.clone()));
            }
        }
        assert_preview_absent(&bases, "/v1/skill", &call).await;
        assert!(calls.try_recv().is_err());
        serving.abort();
        upstream.abort();
        fixture.close().await;
    }
}

fn api_path<'a>(bases: &Value, path: &'a str) -> &'a str {
    if bases["api"].is_null() {
        match path {
            "/v1/discovery" => "/api/v1/discovery",
            "/v1/skill" => "/api/v1/skill",
            _ => path,
        }
    } else {
        path
    }
}

async fn assert_preview_absent(
    bases: &Value,
    path: &str,
    call: &impl AsyncFn(&str, &str, &str, Option<&str>, Value) -> Reply,
) {
    if let Some(previews) = bases["previews"].as_str() {
        let host = Url::parse(previews).unwrap().authority().to_owned();
        assert_eq!(call("GET", path, &host, None, Value::Null).await.0, 404);
    }
}

fn default_discovery(bases: Value) -> Value {
    json!({
        "edition":"self-hosted", "bases":bases,
        "surfaces":CORE_SURFACES.iter().copied()
            .filter(|name| !DEFAULT_OFF_SURFACES.split_whitespace().any(|off| off == *name)).collect::<Vec<_>>(),
        "capabilities":{
            "sign_up":"invite_only", "account":["password","email_verified","username_change"],
            "flow_modes":{"sign_up":"run","recovery":null,"email_change":null,"social_sign_in":null,"session_token":"run"},
            "sign_in_methods":{"password":true,"oidc":[],"email_link":false,"device_code":true},
            "bot_check":null, "notifier_channels":[], "many_orgs":false,
            "create_org":false, "org_join_prompt":false, "limits_shown":false,
            "preview_kinds":[], "search_ranking":false
        }, "extensions":[], "commands":[{"group":"server","verb":"setup-link","surface":"server_settings"}],
        "help_email":null, "default_language":"en"
    })
}
