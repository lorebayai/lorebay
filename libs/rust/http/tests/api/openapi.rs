use http::StatusCode;
use http::header::CONTENT_TYPE;
use serde_json::{Value, json};

use crate::helpers::{call, example_openapi_router, request};

#[tokio::test]
async fn public_document_lists_public_routes_alone() {
    let router = example_openapi_router();
    let (full_status, full_headers, full) = call(router.clone(), request("/openapi.json")).await;
    let (public_status, public_headers, public) = call(router, request("/v1/openapi.json")).await;

    assert_eq!(full_status, StatusCode::OK);
    assert_eq!(public_status, StatusCode::OK);
    assert_eq!(full_headers[CONTENT_TYPE], "application/json");
    assert_eq!(public_headers[CONTENT_TYPE], "application/json");

    let full_paths = full["paths"]
        .as_object()
        .expect("the full document lists its paths");
    let public_paths = public["paths"]
        .as_object()
        .expect("the public document lists its paths");
    assert_eq!(
        full_paths.keys().map(String::as_str).collect::<Vec<_>>(),
        ["/v1/items", "/v1/session/items"],
    );
    assert_eq!(
        public_paths.keys().map(String::as_str).collect::<Vec<_>>(),
        ["/v1/items"],
    );
    assert_eq!(full_paths["/v1/session/items"]["get"]["x-internal"], true);
    assert_eq!(full_paths["/v1/items"]["post"]["x-internal"], true);
    assert!(
        public_paths["/v1/items"].get("post").is_none(),
        "only public operations belong in the public reference"
    );
    let get = &public_paths["/v1/items"]["get"];
    assert_eq!(*get, full_paths["/v1/items"]["get"]);
    assert_list_responses(get);
    assert_list_responses(&full_paths["/v1/session/items"]["get"]);
    let limit = get["parameters"]
        .as_array()
        .and_then(|params| params.iter().find(|param| param["name"] == "limit"))
        .expect("clients need the constraints on the page limit");
    assert_eq!(limit["required"], false);
    assert_eq!(limit["schema"]["minimum"].as_f64(), Some(1.0));
    assert_eq!(limit["schema"]["maximum"].as_f64(), Some(100.0));
    for document in [&full, &public] {
        let schema = &document["components"]["schemas"]["Page_Item"];
        assert_eq!(schema["required"], json!(["items", "next_cursor"]));
        assert_eq!(
            schema["properties"]["next_cursor"]["type"],
            json!(["string", "null"])
        );
    }
}

fn assert_list_responses(get: &Value) {
    for (status, media_type, schema) in [
        ("200", "application/json", "#/components/schemas/Page_Item"),
        (
            "422",
            "application/problem+json",
            "#/components/schemas/ProblemDocument",
        ),
    ] {
        let response = &get["responses"][status];
        assert_eq!(response["content"][media_type]["schema"]["$ref"], schema);
        assert!(
            response["description"]
                .as_str()
                .is_some_and(|description| !description.is_empty()),
            "OpenAPI response entries require descriptions"
        );
    }
}
