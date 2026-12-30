use axum::Router;
use axum::routing::get;
use lorebay_http::ProblemResponse;
use lorebay_messages::{HostCatalogs, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_server::{HostRoute, Listener, Server, ServerError};
use serde_json::Value;

use crate::helpers::Fixture;
use crate::listeners::{configure, request_headers, serve};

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
             ref-decline = Decline\n\
             ref-step-fresh-vendor = Confirm approving { $target } from { $device }? Code { $code }\n",
        ),
        File::new(
            "qaa",
            "reference",
            "ref-gone = «This item is gone.»\n    .title = «Gone»\n\
             review-required = «Review in progress.»\n\
             ref-hold = «Agent waits for host verification.»\n\
             ref-step-fresh-vendor = «Confirm approving { $target } from { $device }? Code { $code }»\n",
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
