use axum::Router;
use axum::routing::get;
use lorebay_config::Checks;
use lorebay_http::ProblemResponse;
use lorebay_messages::{HostCatalogs, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, Server, ServerError, ServerListeners, catalogs};
use serde_json::Value;
use tokio::net::TcpListener;
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::helpers::Fixture;
use crate::listeners::{configure, request, request_headers, serve};
use crate::{REQUEST_TIMEOUT, STARTUP_TIMEOUT};

mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "reference",
            "ref-gone = This item is gone.\n    .title = Gone\n",
        ),
        File::new(
            "qaa",
            "reference",
            "ref-gone = «This item is gone.»\n    .title = «Gone»\n",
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
