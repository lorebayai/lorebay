use anyhow::{Context, Result, bail};
use lorebay_messages::Locale;
use rmcp::ErrorData;
use rmcp::model::{
    ListResourcesResult, MetaObject, ReadResourceResult, RequestMetaObject, Resource,
    ResourceContents,
};
use serde_json::{Map, Value, json};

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

fn escape_json_for_html(json: &str) -> String {
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029")
}

fn messages_table(locale: &str) -> Result<Value> {
    let raw = match locale {
        "en" => include_str!("../messages/en/request-card.json"),
        "qaa" => include_str!("../messages/qaa/request-card.json"),
        other => bail!("missing request card message table for locale {other}"),
    };
    serde_json::from_str(raw)
        .with_context(|| format!("invalid request card message table for locale {locale}"))
}

fn render_document(display_name: &str, offered: &[&str]) -> Result<String> {
    let mut tables = Map::new();
    tables.insert("en".to_owned(), messages_table("en")?);
    for locale in offered {
        if !tables.contains_key(*locale) {
            tables.insert((*locale).to_owned(), messages_table(locale)?);
        }
    }
    let json = serde_json::to_string(&Value::Object(tables))
        .context("serialize request card message tables")?;
    let escaped = escape_json_for_html(&json);
    let template = include_str!("request-card.html");
    let (before, after_open) = template
        .split_once(MESSAGES_OPEN)
        .context("missing request card messages script tag")?;
    let (placeholder, after_close) = after_open
        .split_once("</script>")
        .context("unterminated request card messages script tag")?;
    if placeholder.trim() != "{}" {
        bail!("request card messages script tag must hold {{}} placeholder");
    }
    let with_messages = format!("{before}{MESSAGES_OPEN}{escaped}</script>{after_close}");
    let product = format!("data-product-name=\"{}\"", escape_attr(display_name));
    Ok(with_messages.replacen("data-product-name=\"\"", &product, 1))
}

pub(super) fn document(display_name: &str, offered: &[Locale]) -> Result<String> {
    let locales: Vec<&str> = offered.iter().copied().map(Locale::as_str).collect();
    render_document(display_name, &locales)
}

const MESSAGES_OPEN: &str = "<script type=\"application/json\" id=\"messages\">";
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

#[cfg(test)]
mod tests {
    use super::{escape_json_for_html, render_document};

    #[test]
    fn escapes_html_and_line_separators_in_json() {
        let escaped = escape_json_for_html("<>&\u{2028}\u{2029}");
        assert_eq!(escaped, r"\u003c\u003e\u0026\u2028\u2029");
    }

    #[test]
    fn refuses_offered_locale_without_table() {
        let error = render_document("Lorebay", &["xx"]).unwrap_err();
        assert!(error.to_string().contains("xx"), "{error}");
    }
}
