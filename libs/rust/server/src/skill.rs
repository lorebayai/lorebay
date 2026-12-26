use axum::body::Bytes;
use axum::extract::State;
use axum::http::header;
use axum::response::IntoResponse;
use serde_json::Value;

pub(crate) const SKILL_PATH: &str = "/v1/skill";

const SKILL_TEMPLATE: &str = include_str!("../../../../skill/skills/lorebay/SKILL.md");

#[derive(Clone, Debug)]
pub(crate) struct SkillDocument(pub(crate) Bytes);

pub(crate) fn build(discovery: &Value, standalone_tools: &[(&str, &str)]) -> Bytes {
    Bytes::from(render(discovery, standalone_tools).into_bytes())
}

fn render(discovery: &Value, standalone_tools: &[(&str, &str)]) -> String {
    let extensions = extension_descriptions(discovery);
    let tools = extra_tools(discovery, standalone_tools);
    if extensions.is_empty() && tools.is_empty() {
        return SKILL_TEMPLATE.to_owned();
    }
    let mut out = SKILL_TEMPLATE.trim_end().to_owned();
    if !extensions.is_empty() {
        out.push_str("\n\n## Extensions on this server\n");
        for description in extensions {
            out.push_str("\n- ");
            out.push_str(&indent_item(description));
        }
    }
    if !tools.is_empty() {
        out.push_str("\n\n## Extra tools on this server\n");
        for (name, description) in tools {
            out.push_str("\n- `");
            out.push_str(name);
            out.push_str("`: ");
            out.push_str(&indent_item(description));
        }
    }
    out.push('\n');
    out
}

fn extension_descriptions(discovery: &Value) -> Vec<&str> {
    discovery
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|ext| ext.get("description").and_then(Value::as_str))
        .map(str::trim)
        .filter(|description| !description.is_empty())
        .collect()
}

fn extra_tools<'a>(
    discovery: &'a Value,
    standalone_tools: &[(&'a str, &'a str)],
) -> Vec<(&'a str, &'a str)> {
    let listed = discovery
        .get("extensions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|ext| ext.get("tools").and_then(Value::as_array))
        .flatten()
        .filter_map(|tool| {
            let name = tool.get("name").and_then(Value::as_str)?;
            let description = tool.get("description").and_then(Value::as_str)?;
            Some((name, description))
        });
    listed
        .chain(standalone_tools.iter().copied())
        .map(|(name, description)| (name.trim(), description.trim()))
        .filter(|(name, description)| !name.is_empty() && !description.is_empty())
        .collect()
}

fn indent_item(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\n', "\n  ")
}

#[utoipa::path(get, path = "/v1/skill", operation_id = "get_skill", security(()), responses(
    (status = 200, description = "The server's rendered agent skill", content_type = "text/markdown; charset=utf-8", body = String)
))]
pub(crate) async fn get_skill(
    State(SkillDocument(skill)): State<SkillDocument>,
) -> impl IntoResponse {
    (
        [(header::CONTENT_TYPE, "text/markdown; charset=utf-8")],
        skill,
    )
}
