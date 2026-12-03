use http::StatusCode;
use http::header::CONTENT_TYPE;
use serde_json::{Value, json};

use crate::helpers::{call, example_openapi_router, openapi_router, request};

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
}

#[tokio::test]
async fn public_document_filters_reusable_path_items() {
    let document = serde_json::from_value(json!({
        "openapi": "3.1.0",
        "info": {"title": "Items", "version": "1"},
        "paths": {
            "/v1/external": {"$ref": "items.json#/components/pathItems/SessionItems"},
            "/v1/items": {"$ref": "#/components/pathItems/Items", "summary": "Items"},
            "/v1/unresolved": {"$ref": "#/components/pathItems/SessionItems%2Fmissing"},
            "/v1/session/items": {"$ref": "#/components/pathItems/SessionItems"},
            "/v1/session/alias": {"$ref": "#/components/pathItems/SessionAlias"},
            "/v1/session/encoded-name": {"$ref": "#/components/pathItems/%53essionItems"},
            "/v1/session/encoded-prefix": {"$ref": "#%2F%63omponents/%70athItems/SessionItems"}
        },
        "components": {"pathItems": {
            "Items": {
                "$ref": "#/components/pathItems/SessionItems",
                "get": {"responses": {"200": {"description": "Listed items"}}},
                "put": {"x-internal": true, "responses": {"204": {"description": "Replaced items"}}}
            },
            "SessionItems": {
                "description": "Item operations",
                "post": {"x-internal": true, "responses": {"204": {"description": "Updated items"}}}
            },
            "SessionAlias": {"$ref": "#/components/pathItems/SessionItems"}
        }}
    }))
    .expect("the fixture must represent a document with reusable path items");
    let router = openapi_router(document);
    let (full_status, _, full) = call(router.clone(), request("/openapi.json")).await;
    let (public_status, _, public) = call(router, request("/v1/openapi.json")).await;

    assert_eq!(full_status, StatusCode::OK);
    assert_eq!(public_status, StatusCode::OK);
    assert_eq!(
        full["paths"]["/v1/session/items"]["$ref"],
        "#/components/pathItems/SessionItems"
    );
    let full_items = &full["components"]["pathItems"];
    assert_eq!(full_items["SessionItems"]["post"]["x-internal"], true);
    assert_eq!(full_items["Items"]["put"]["x-internal"], true);

    assert!(
        public["paths"]
            == json!({
                "/v1/external": {"$ref": "items.json#/components/pathItems/SessionItems"},
                "/v1/items": {"$ref": "#/components/pathItems/Items", "summary": "Items"},
                "/v1/unresolved": {"$ref": "#/components/pathItems/SessionItems%2Fmissing"}
            }),
        "only public operations and unresolved references belong in the public paths"
    );
    let public_items = &public["components"]["pathItems"];
    assert!(
        public_items["Items"]
            == json!({
                "$ref": "#/components/pathItems/SessionItems",
                "get": {"responses": {"200": {"description": "Listed items"}}}
            }),
        "filtering a mixed path preserves its public operation and reference"
    );
    assert!(
        public_items["SessionItems"] == json!({"description": "Item operations"}),
        "a filtered path item still supplies metadata to its callers"
    );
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
