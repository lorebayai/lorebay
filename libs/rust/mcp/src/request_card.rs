use lorebay_messages::message;
use rmcp::ErrorData;
use rmcp::model::{
    ListResourcesResult, MetaObject, ReadResourceResult, RequestMetaObject, Resource,
    ResourceContents,
};
use serde_json::{Value, json};

use crate::messages;

pub(super) const URI: &str = "ui://requests/request-card.html";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum ReadMode {
    Card,
    Ordinary,
}

impl ReadMode {
    pub(super) fn for_call(name: &str, meta: &RequestMetaObject) -> Self {
        if name == "get_request" && meta.get(READ_MARKER) == Some(&Value::Bool(true)) {
            Self::Card
        } else {
            Self::Ordinary
        }
    }
}

pub(super) fn list() -> ListResourcesResult {
    ListResourcesResult::with_all_items(vec![
        Resource::new(URI, "request-card")
            .with_title("Request card")
            .with_mime_type(MIME_TYPE)
            .with_meta(resource_meta()),
    ])
}

pub(super) fn read(uri: &str, html: &str) -> Result<ReadResourceResult, ErrorData> {
    if uri != URI {
        return Err(ErrorData::resource_not_found("Resource not found", None));
    }
    Ok(ReadResourceResult::new(vec![
        ResourceContents::text(html, URI)
            .with_mime_type(MIME_TYPE)
            .with_meta(resource_meta()),
    ]))
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\r', "&#13;")
}

pub(super) fn document(display_name: &str) -> String {
    let attrs = [
        ("data-product-name", display_name.to_owned()),
        (
            "data-proposal-label",
            message!(messages, "mcp-card-proposal-kind").english(),
        ),
        (
            "data-offer-label",
            message!(messages, "mcp-card-offer-kind").english(),
        ),
        (
            "data-offer-waiting",
            message!(messages, "mcp-card-offer-waiting").english(),
        ),
        (
            "data-offer-open",
            message!(messages, "mcp-card-offer-open").english(),
        ),
        (
            "data-offer-answered",
            message!(messages, "mcp-card-offer-answered").english(),
        ),
        (
            "data-offer-withdrawn",
            message!(messages, "mcp-card-offer-withdrawn").english(),
        ),
    ];
    let replacement = attrs
        .iter()
        .map(|(name, value)| format!("{name}=\"{}\"", escape_attr(value)))
        .collect::<Vec<_>>()
        .join(" ");
    include_str!("request-card.html").replacen("data-product-name=\"\"", &replacement, 1)
}

const MIME_TYPE: &str = "text/html;profile=mcp-app";
const HOST_FONT_ORIGIN: &str = "https://assets.claude.ai";
const READ_MARKER: &str = "lorebay/request-card-read";

fn resource_meta() -> MetaObject {
    let mut meta = MetaObject::new();
    meta.insert(
        "ui".to_owned(),
        json!({"prefersBorder": false, "csp": {"resourceDomains": [HOST_FONT_ORIGIN]}}),
    );
    meta
}
