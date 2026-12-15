use std::collections::HashSet;

use http::StatusCode;
use http::header::CONTENT_TYPE;
use lorebay_http::filter_openapi;
use percent_encoding::percent_decode_str;
use serde_json::{Map, Value, json};
use utoipa::openapi::OpenApi;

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
    for document in [&full, &public] {
        let schema = &document["components"]["schemas"]["Page_Item"];
        assert_eq!(schema["required"], json!(["items", "next_cursor"]));
        assert_eq!(
            schema["properties"]["next_cursor"]["type"],
            json!(["string", "null"])
        );
    }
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

#[tokio::test]
async fn public_document_preserves_operations_and_metadata_across_local_path_references() {
    let document = local_reference_document();
    assert_predicate_references(&document);
    let gated = filter_openapi(&document, |path, method, _| {
        path != Some("/v1/items/alias") && !(path == Some("/v1/mixed") && method == "get")
    });
    assert!(!gated.paths.paths.contains_key("/v1/items/alias"));
    assert!(gated.paths.paths["/v1/mixed"].get.is_none());
    let original = serde_json::to_value(&document).expect("the fixture renders a full document");
    let router = openapi_router(document);
    let (full_status, full_headers, full) = call(router.clone(), request("/openapi.json")).await;
    let (public_status, public_headers, public) = call(router, request("/v1/openapi.json")).await;

    assert_eq!(full_status, StatusCode::OK);
    assert_eq!(public_status, StatusCode::OK);
    assert_eq!(full_headers[CONTENT_TYPE], "application/json");
    assert_eq!(public_headers[CONTENT_TYPE], "application/json");
    assert_eq!(full, original);
    assert_eq!(public["x-example"], full["x-example"]);

    let paths = public["paths"]
        .as_object()
        .expect("public paths are visible");
    assert_eq!(
        paths.keys().map(String::as_str).collect::<Vec<_>>(),
        [
            "/events",
            "/v1/items",
            "/v1/items/alias",
            "/v1/mixed",
            "/v1/mixed-webhook",
            "/v1/notice",
            "/v1/shared-parameter"
        ],
    );
    assert_eq!(
        paths["/v1/items/alias"]["$ref"],
        full["paths"]["/v1/items/alias"]["$ref"]
    );
    assert_eq!(
        resolved_path(&public, &paths["/v1/items/alias"]),
        resolved_path(&full, &full["paths"]["/v1/items"])
    );
    assert_mixed_references(&full, &public);
    assert_shared_parameter(&full, &public);
    assert_eq!(full["paths"]["/events"]["post"]["x-internal"], true);
    assert_shared_operation_metadata(&full, &public);
    assert_referenced_schemas(&full, &public);
}

#[expect(
    clippy::expect_used,
    reason = "document readers need valid projected references"
)]
fn assert_predicate_references(document: &OpenApi) {
    let mut full = serde_json::to_value(document).expect("the fixture renders a document");
    let retained = serde_json::to_value(filter_openapi(document, |_, _, _| true))
        .expect("the projection renders a document");
    assert_eq!(
        retained["paths"]["/events"]["get"], full["paths"]["/events"]["get"],
        "references to retained Internal operations stay at their original locations"
    );
    full["paths"]["/events"]["post"]["x-internal"] = json!(false);
    let document = serde_json::from_value(full.clone()).expect("the fixture uses public metadata");
    let filtered = filter_openapi(&document, |path, method, _| {
        !(path == Some("/events") && method == "post")
    });
    let filtered = serde_json::to_value(filtered).expect("the projection renders a document");
    assert_shared_operation_metadata(&full, &filtered);
    assert_eq!(
        filtered["components"]["schemas"]["Event"], full["components"]["schemas"]["Event"],
        "relocated responses keep their schema definitions"
    );

    full["components"]["pathItems"]["Alias"] = full["paths"]["/v1/items/alias"].clone();
    for reference in ["#/paths/~1v1~1items", "#/components/pathItems/Alias"] {
        full["paths"]["/v1/items/alias"]["$ref"] = json!(reference);
        let document = serde_json::from_value(full.clone()).expect("the alias resolves locally");
        let filtered = filter_openapi(&document, |path, _, _| path != Some("/v1/items"));
        let filtered = serde_json::to_value(filtered).expect("the projection renders a document");
        assert!(
            filtered["paths"].get("/v1/items").is_none(),
            "disabled concrete routes stay out of the projection"
        );
        assert_eq!(
            resolved_path(&filtered, &filtered["paths"]["/v1/items/alias"]),
            resolved_path(&full, &full["paths"]["/v1/items"]),
            "enabled aliases retain the operations and metadata of their disabled target"
        );
    }
}

#[expect(
    clippy::expect_used,
    reason = "document readers need the reachable component definitions"
)]
fn assert_referenced_schemas(full: &Value, public: &Value) {
    let schemas = public["components"]["schemas"]
        .as_object()
        .expect("public references require their schema definitions");
    let full_schemas = &full["components"]["schemas"];
    assert_eq!(
        schemas.keys().map(String::as_str).collect::<HashSet<_>>(),
        HashSet::from(["Event", "PublicRecord", "RecursiveField", "WebhookBody"]),
        "readers need the schemas reached through public paths, repaired references and webhooks"
    );
    for (name, schema) in schemas {
        assert_eq!(
            schema, &full_schemas[name],
            "public readers need the complete definitions of retained schemas"
        );
    }
}

fn assert_shared_operation_metadata(full: &Value, public: &Value) {
    let events = &public["paths"]["/events"];
    let removed = &full["paths"]["/events"]["post"];
    assert!(
        events.get("post").is_none(),
        "removed operations stay out of the projection"
    );
    let full_get = &full["paths"]["/events"]["get"];
    let public_get = &events["get"];
    for (description, original, retained, target) in [
        (
            "query parameter",
            &full_get["parameters"][0],
            &public_get["parameters"][0],
            &removed["parameters"][0],
        ),
        (
            "successful response",
            &full_get["responses"]["200"],
            &public_get["responses"]["200"],
            &removed["responses"]["200"],
        ),
    ] {
        assert!(
            resolved_definition(full, original) == Some(target),
            "the full document resolves the shared operation metadata"
        );
        assert!(
            resolved_definition(public, retained) == Some(target),
            "public readers need the same {description} definition"
        );
    }
}

fn resolved_definition<'a>(document: &'a Value, definition: &'a Value) -> Option<&'a Value> {
    match definition.get("$ref").and_then(Value::as_str) {
        Some(reference) => reference_target(document, reference),
        None => Some(definition),
    }
}

#[expect(
    clippy::expect_used,
    reason = "document readers need the shared parameter definition"
)]
fn assert_shared_parameter(full: &Value, public: &Value) {
    let parameters = &public["paths"]["/v1/shared-parameter"]["get"]["parameters"];
    let reference = parameters[0]["$ref"]
        .as_str()
        .expect("the public operation uses the reusable parameter");
    let target = &full["paths"]["/v1/session/shortcut"]["parameters"][0];
    assert_eq!(target["name"], "limit");
    assert_eq!(target["in"], "query");
    assert_eq!(target["schema"]["type"], "integer");
    assert_eq!(
        reference_target(public, reference),
        Some(target),
        "the parameter keeps its full definition when the original path is removed"
    );
    assert!(
        reference.ends_with("/parameters/0"),
        "the relocation keeps the parameter's position on the Path Item"
    );
    assert_eq!(
        parameters[1],
        full["paths"]["/v1/shared-parameter"]["get"]["parameters"][1]
    );
    assert_eq!(
        parameters[2],
        full["paths"]["/v1/shared-parameter"]["get"]["parameters"][2]
    );
}

fn assert_mixed_references(full: &Value, public: &Value) {
    let paths = &public["paths"];
    let mixed = resolved_path(public, &paths["/v1/mixed"]);
    assert_eq!(mixed["post"], full["paths"]["/v1/mixed"]["post"]);
    assert_eq!(mixed["summary"], "Items");
    assert_eq!(mixed["description"], "Item operations");
    assert_eq!(
        mixed["parameters"],
        full["paths"]["/v1/session/~items"]["parameters"]
    );
    assert_eq!(
        mixed["servers"],
        json!([{"url": "https://lorebay.example.com"}])
    );
    assert!(
        !mixed.contains_key("get"),
        "internal operations stay out of public paths"
    );

    let webhook = resolved_path(public, &paths["/v1/mixed-webhook"]);
    assert_eq!(webhook["get"], full["paths"]["/v1/mixed-webhook"]["get"]);
    assert_eq!(webhook["description"], "Notice operations");
    assert!(
        !webhook.contains_key("post"),
        "an internal webhook operation stays private"
    );

    let notice = resolved_path(public, &paths["/v1/notice"]);
    assert_eq!(notice["description"], "Callback operations");
    let callback = resolved_path(full, &full["paths"]["/v1/notice"]);
    assert_eq!(notice["post"], callback["post"]);
    assert!(
        !notice.contains_key("delete"),
        "an internal callback operation stays private"
    );
}

#[expect(
    clippy::expect_used,
    reason = "an invalid fixture cannot exercise local references"
)]
fn local_reference_document() -> OpenApi {
    let public_get = json!({"responses": {"200": {
        "description": "Listed items",
        "content": {"application/json": {
            "schema": {"$ref": "#%2Fcomponents/schemas/Public%52ecord/properties/value~1with~0mark"}
        }}
    }}});
    let mut list = public_get.clone();
    list["parameters"] = json!([
        {"$ref": "#/paths/~1v1~1session~1shortcut/parameters/0"},
        {"$ref": "#/paths/~1v1~1session~1shortcut/parameters/1"},
        {"$ref": "parameters.json#/Limit"}
    ]);
    let public_post = json!({"responses": {"204": {"description": "Updated items"}}});
    let internal = json!({"x-internal": true, "responses": {"200": {
        "description": "Updated session",
        "content": {"application/json": {"schema": {"$ref": "#/components/schemas/InternalRecord"}}}
    }}});
    serde_json::from_value(json!({
        "openapi": "3.1.0",
        "info": {"title": "Items", "version": "1"},
        "x-example": {"post": {"x-internal": true}},
        "paths": {
            "/events": shared_operation_path(),
            "/v1/items": {"get": public_get},
            "/v1/items/alias": {"$ref": "#/paths/~1v1~1items"},
            "/v1/session/~items": {
                "get": internal,
                "description": "Item operations",
                "parameters": [{"name": "item", "in": "query", "required": false, "schema": {"type": "string"}}],
                "servers": [{"url": "https://lorebay.example.com"}]
            },
            "/v1/session/direct": {"$ref": "#%2Fpaths%2F~1v1~1session~1~0items"},
            "/v1/session/chained": {"$ref": "#/components/pathItems/Session"},
            "/v1/session/cycle": {"$ref": "#/components/pathItems/Cycle"},
            "/v1/session/webhook": {"$ref": "#/webhooks/Notice"},
            "/v1/session/shortcut": {
                "$ref": "#/webhooks/Notice",
                "parameters": [{"name": "limit", "in": "query", "required": false, "schema": {"type": "integer"}}]
            },
            "/v1/shared-parameter": {"get": list},
            "/v1/mixed": {"$ref": "#/components/pathItems/Session", "post": public_post},
            "/v1/mixed-webhook": {"$ref": "#/webhooks/Notice", "get": public_get},
            "/v1/session/callback-owner": {
                "post": {
                    "x-internal": true,
                    "responses": {"204": {"description": "Registered notice"}},
                    "callbacks": {"notice": {"{$request.body#/url}": {
                        "description": "Callback operations",
                        "post": public_post,
                        "delete": internal
                    }}}
                }
            },
            "/v1/notice": {"$ref": "#/paths/~1v1~1session~1callback-owner/post/callbacks/notice/%7B%24request.body%23~1url%7D"}
        },
        "components": reference_components(&internal),
        "webhooks": reference_webhooks(&internal)
    }))
    .expect("the fixture uses valid local Path Item references")
}

fn reference_webhooks(internal: &Value) -> Value {
    json!({
        "Delivery": {"post": {
            "requestBody": {"content": {"application/json": {"schema": {"$ref": "#/components/schemas/WebhookBody"}}}},
            "responses": {"204": {"description": "Notice received"}}
        }},
        "Notice": {"description": "Notice operations", "post": internal}
    })
}

fn reference_components(internal: &Value) -> Value {
    json!({
        "pathItems": {
            "Cycle": {"$ref": "#/components/pathItems/CycleAlias", "get": internal},
            "CycleAlias": {"$ref": "#/components/pathItems/Cycle"},
            "Session": {"$ref": "#/paths/~1v1~1session~1direct", "summary": "Items"}
        },
        "parameters": {
            "ComponentField": {
                "name": "component", "in": "query", "required": false, "schema": {"$ref": "#/components/schemas/ComponentField"}
            }
        },
        "schemas": {
            "PublicRecord": {"type": "object", "properties": {
                "value/with~mark": {"type": "string"},
                "child": {"$ref": "#/components/schemas/RecursiveField"}
            }},
            "RecursiveField": {"$ref": "#/components/schemas/PublicRecord"},
            "InternalRecord": {"$ref": "#/components/schemas/InternalChild"},
            "InternalChild": {"$ref": "#/components/schemas/InternalRecord"},
            "Orphan": {"type": "string"},
            "ComponentField": {"type": "string"},
            "Event": {"type": "string"},
            "WebhookBody": {"type": "string"}
        }
    })
}

fn shared_operation_path() -> Value {
    json!({
        "get": {
            "parameters": [{"$ref": "#/paths/~1events/post/parameters/0"}],
            "responses": {"200": {"$ref": "#/paths/~1events/post/responses/200"}}
        },
        "post": {
            "x-internal": true,
            "parameters": [{"in": "query", "name": "view", "required": false, "schema": {"type": "string"}}],
            "responses": {"200": {
                "description": "Events",
                "content": {"application/json": {
                    "schema": {"type": "array", "items": {"$ref": "#/components/schemas/Event"}}
                }}
            }}
        }
    })
}

#[expect(
    clippy::expect_used,
    reason = "public references must resolve for document readers"
)]
fn resolved_path<'a>(document: &'a Value, mut path: &'a Value) -> Map<String, Value> {
    let mut resolved = Map::new();
    let mut visited = HashSet::new();
    loop {
        let item = path
            .as_object()
            .expect("a path reference resolves to a Path Item");
        for (key, value) in item.iter().filter(|(key, _)| *key != "$ref") {
            resolved.entry(key).or_insert_with(|| value.clone());
        }
        let Some(reference) = item.get("$ref").and_then(Value::as_str) else {
            return resolved;
        };
        assert!(
            visited.insert(reference),
            "the fixture references are acyclic"
        );
        path = reference_target(document, reference)
            .expect("a public path reference stays resolvable");
    }
}

fn reference_target<'a>(document: &'a Value, reference: &str) -> Option<&'a Value> {
    let fragment = reference.strip_prefix('#')?;
    let pointer = percent_decode_str(fragment).decode_utf8().ok()?;
    document.pointer(&pointer)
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
