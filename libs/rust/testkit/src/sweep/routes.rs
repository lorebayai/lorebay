use anyhow::{Context, Result, ensure};
use futures_util::{StreamExt, TryStreamExt, stream};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use crate::{AuthKind, OrgHandle, PersonHandle, RunningServer, SetupLinks, TokenHandle};

use super::mcp::tool;
use super::{Ledger, record, text};

// Audited against auth::routes, audit::routes, web_api::routes and file_routes.
// The dynamic OpenAPI gate below catches documented additions missing from this table.
pub const NAMESPACE_ROUTES: &[(&str, &str)] = &[
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ask-sponsor",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/edit-review",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/offer",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/accept",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/block",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/answer",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/ack",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/text",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/versions/{version}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/history",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/outline",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bearings",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/dead-ends",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/done-condition",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/bind",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/gates",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/drop",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/make-standing",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/reopen",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/confirm",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/not-yet",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/join",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/pursue",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/release",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/checks/{check}/findings",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/plan/revisions",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/rounds",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/propose",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/changes",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/approve",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/spend-reports",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/updates",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/goals"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/goals"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}",
    ),
    ("GET", "/v1/namespaces/{namespace}/goals"),
    ("GET", "/v1/namespaces/{namespace}/changes"),
    ("GET", "/v1/namespaces/{namespace}/search"),
    ("GET", "/v1/namespaces/{namespace}/feed"),
    ("GET", "/v1/namespaces/{namespace}/feed/mutes"),
    ("POST", "/v1/namespaces/{namespace}/feed/mutes"),
    ("DELETE", "/v1/namespaces/{namespace}/feed/mutes/{mute}"),
    ("GET", "/v1/namespaces/{namespace}/since-you-looked"),
    ("POST", "/v1/namespaces/{namespace}/mark-seen"),
    ("GET", "/v1/namespaces/{namespace}/home/layout"),
    ("POST", "/v1/namespaces/{namespace}/home/layout"),
    ("PATCH", "/v1/namespaces/{namespace}/home/layout"),
    ("POST", "/v1/namespaces/{namespace}/home/layout/restore"),
    ("GET", "/v1/namespaces/{namespace}/views/{view}"),
    ("PATCH", "/v1/namespaces/{namespace}/views/{view}"),
    ("POST", "/v1/namespaces/{namespace}/home/opens"),
    ("PATCH", "/v1/namespaces/{namespace}/home/template"),
    ("PATCH", "/v1/namespaces/{namespace}/home/pins"),
    (
        "POST",
        "/v1/namespaces/{namespace}/home/suggestions/{suggestion}/hide",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/mark-seen",
    ),
    ("POST", "/v1/namespaces/{namespace}/exports"),
    ("GET", "/v1/namespaces/{namespace}/exports"),
    ("GET", "/v1/namespaces/{namespace}/exports/{export}"),
    ("GET", "/v1/namespaces/{namespace}/exports/{export}/content"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/changes"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/viewers"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/layout"),
    ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}/layout"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/layout/restore",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/template",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/setup-card/hide",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/pins"),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/pins"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}/move",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/pins/{record}",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/requests/{request}/answer",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/requests/{request}/approve",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/requests/{request}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/requests/{request}/withdraw",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/offer",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/ask-sponsor",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/ask",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/ask-approval",
    ),
    ("POST", "/v1/namespaces/{namespace}/requests/ask-approval"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/answer",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/approve",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/not-me",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/hand-off",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/requests/{request}/hand-off",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/reassign",
    ),
    ("DELETE", "/v1/namespaces/{namespace}/people/{person}"),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/agents/{agent}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
    ),
    ("GET", "/v1/namespaces/{namespace}/tasks"),
    ("GET", "/v1/namespaces/{namespace}/tasks/{task}"),
    ("GET", "/v1/namespaces/{namespace}"),
    ("GET", "/v1/namespaces/{namespace}/agents"),
    ("GET", "/v1/namespaces/{namespace}/agents/{agent}"),
    ("GET", "/v1/namespaces/{namespace}/agents/{agent}/arrivals"),
    ("GET", "/v1/namespaces/{namespace}/agents/{agent}/prompt"),
    (
        "GET",
        "/v1/namespaces/{namespace}/agents/{agent}/session-start",
    ),
    ("GET", "/v1/namespaces/{namespace}/agents/{agent}/sign-ins"),
    ("GET", "/v1/namespaces/{namespace}/tokens"),
    ("POST", "/v1/namespaces/{namespace}/tokens"),
    ("POST", "/v1/namespaces/{namespace}/tokens/{token}/revoke"),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/cli-sign-ins/{cli_sign_in}",
    ),
    ("GET", "/v1/namespaces/{namespace}/audit-events"),
    ("POST", "/v1/namespaces/{namespace}/join"),
    ("GET", "/v1/namespaces/{namespace}/join-prompt"),
    ("GET", "/v1/namespaces/{namespace}/session-start"),
    ("GET", "/v1/namespaces/{namespace}/sign-ins"),
    ("GET", "/v1/namespaces/{namespace}/sign-ins/{sign_in}"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/join-prompt",
    ),
    ("GET", "/v1/namespaces/{namespace}/figures/{figure}"),
    ("GET", RETURNED_FAILED),
    ("GET", TASK_OUTCOMES),
    ("GET", AGENT_SPEND),
    ("GET", "/v1/namespaces/{namespace}/files"),
    ("GET", "/v1/namespaces/{namespace}/people"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/suggestions",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/goals/{goal}/suggestions",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/withdraw",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/read-back",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/correct",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/address",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/decline",
    ),
    ("GET", "/v1/namespaces/{namespace}/requests"),
    ("GET", "/v1/namespaces/{namespace}/requests/{request}"),
    ("GET", "/v1/namespaces/{namespace}/spaces"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}"),
    ("DELETE", "/v1/namespaces/{namespace}/spaces/{space}"),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/files"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/storage",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/tasks",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/content",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/compare",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/report",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/restore",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/withdraw-report",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/files/versions",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/versions/trim",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/knowledge"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/health",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/health/reads",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/rules",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/members"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/requests"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
    ),
    ("GET", "/v1/namespaces/{namespace}/spaces/{space}/tasks"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/history",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
    ),
    ("PATCH", "/v1/namespaces/{namespace}/people/{person}"),
    ("PATCH", "/v1/namespaces/{namespace}/spaces/{space}"),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/members/{member}",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/agents/{agent}/disconnect",
    ),
    ("POST", "/v1/namespaces/{namespace}/agents/{agent}/runs"),
    ("POST", "/v1/namespaces/{namespace}/agents/{agent}/ok"),
    ("POST", "/v1/namespaces/{namespace}/agents/{agent}/decline"),
    (
        "POST",
        "/v1/namespaces/{namespace}/write-keys/{write_key}/outcome",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/sign-ins/current/claim-renewals",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/sign-ins/current/renewal-token",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/sign-ins/{sign_in}/disconnect",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/archive"),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/restore"),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/join"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/join-as-owner",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/leave"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/rotate-join-code",
    ),
    ("POST", "/v1/namespaces/{namespace}/people"),
    ("POST", "/v1/namespaces/{namespace}/sign-ins"),
    ("POST", "/v1/namespaces/{namespace}/step-ups"),
    ("POST", "/v1/namespaces/{namespace}/spaces"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/attach",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/move",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/restore",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/not-me",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/review-date",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/rule",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/up-to-date",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/members"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context/propose",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/approve",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/personal-context/proposals/{proposal}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
    ),
    ("POST", "/v1/namespaces/{namespace}/spaces/{space}/tasks"),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/blockers/{blocker}",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/link",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify",
    ),
    ("GET", "/v1/namespaces/{namespace}/inbox"),
    ("GET", "/v1/namespaces/{namespace}/inbox/counts"),
    ("POST", "/v1/namespaces/{namespace}/inbox/mark-read"),
    ("GET", "/v1/namespaces/{namespace}/inbox/{update}"),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments/{comment}/text",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments/{comment}/text",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments/{comment}/text",
    ),
    (
        "GET",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments",
    ),
    (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}",
    ),
    (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments/{comment}/text",
    ),
    (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/comments",
    ),
];

const RETURNED_FAILED: &str = "/v1/namespaces/{namespace}/figures/returned-failed";
const TASK_OUTCOMES: &str = "/v1/namespaces/{namespace}/spaces/{space}/tasks/outcomes";
const AGENT_SPEND: &str = "/v1/namespaces/{namespace}/figures/agent-spend";
const MISSING_NAMESPACE_ID: &str = "019b0200-0000-7000-8000-000000000098";

const COMMENT_COLLECTIONS: [&str; 4] = [
    "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/comments",
    "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{key}/comments",
    "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/comments",
    "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/comments",
];

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Target {
    pub namespace: OrgHandle,
    pub owner: PersonHandle,
    pub agent: TokenHandle,
    pub space: Value,
    pub task: Value,
    pub suggestion: Value,
    pub entry: Value,
    pub goal: Value,
    pub request: Value,
    pub file: Value,
    pub store: Value,
    pub person_id: String,
    pub agent_id: String,
    pub sign_in_id: String,
    pub join_code: String,
}

impl Target {
    pub fn path(&self, template: &str) -> Result<String> {
        Ok(template
            .replace("{namespace}", &self.namespace.slug)
            .replace("{space}", text(&self.space, "slug")?)
            .replace("{task}", text(&self.task, "key")?)
            .replace("{blocker}", "T-999")
            .replace("{item}", "V-1")
            .replace("{figure}", "done-lately")
            .replace("{goal}", text(&self.goal, "key")?)
            .replace("{check}", "C-1")
            .replace("{entry}", text(&self.entry, "key")?)
            .replace("{key}", text(&self.entry, "key")?)
            .replace("{request}", text(&self.request, "key")?)
            .replace("{proposal}", text(&self.request["proposals"][0], "id")?)
            .replace("{file}", text(&self.file, "key")?)
            .replace("{record}", text(&self.file, "id")?)
            .replace("{comment}", "1")
            .replace("{version}", "1")
            .replace("{member}", &self.owner.username)
            .replace("{person}", &self.person_id)
            .replace("{agent}", &self.agent_id)
            .replace("{sign_in}", &self.sign_in_id)
            .replace("{cli_sign_in}", "019b0200-0000-7000-8000-000000000099")
            .replace("{export}", "019b0200-0000-7000-8000-000000000099")
            .replace("{write_key}", "019b0200-0000-7000-8000-000000000099")
            .replace("{update}", "up_7k2m")
            .replace(
                "{suggestion}",
                if template.contains("/home/suggestions/") {
                    "setup_line"
                } else {
                    text(&self.suggestion, "key")?
                },
            )
            .replace("{view}", "live_view"))
    }

    pub async fn snapshot(&self, server: &RunningServer) -> Result<Vec<Value>> {
        let mut values = Vec::new();
        for suffix in ["spaces", "people", "agents"] {
            let path = format!("/v1/namespaces/{}/{suffix}", self.namespace.slug);
            values.push(read(server, &path, &self.owner.browser).await?);
        }
        values.extend(self.space_snapshot(server).await?);
        Ok(values)
    }

    pub(super) async fn space_snapshot(&self, server: &RunningServer) -> Result<Vec<Value>> {
        let mut values = Vec::new();
        // Read the request detail first because a person read records proposal views.
        for template in [
            "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}?include=outline",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/{entry}/history",
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
        ]
        .into_iter()
        .chain(COMMENT_COLLECTIONS)
        {
            values.push(read(server, &self.path(template)?, &self.owner.browser).await?);
        }
        for suffix in [
            "",
            "/tasks",
            "/goals",
            "/knowledge",
            "/members",
            "/requests",
            "/files",
            "/pins",
        ] {
            let path = self.path(&format!(
                "/v1/namespaces/{{namespace}}/spaces/{{space}}{suffix}"
            ))?;
            values.push(read(server, &path, &self.owner.browser).await?);
        }
        Ok(values)
    }
}

pub async fn provision(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
) -> Result<Target> {
    provision_named(
        server,
        owner,
        namespace,
        ("Private sweep space", "sweep-agent"),
    )
    .await
}

pub(super) async fn provision_named(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
    (name, agent_name): (&str, &str),
) -> Result<Target> {
    let space = create_sweep_space(server, owner, namespace, name).await?;
    let (agent, join_code, joined) = provision_agent(server, owner, namespace, &space, agent_name)
        .await
        .with_context(|| format!("join fixture agent in {name}"))?;
    let task = tool(
        server,
        namespace,
        &agent,
        "start_task",
        json!({"space_id":space["id"], "title":"tenant-private-marker"}),
    )
    .await?;
    let base = format!(
        "/v1/namespaces/{}/spaces/{}",
        namespace.slug,
        text(&space, "slug")?
    );
    let (entry, request) =
        provision_knowledge(server, (owner, namespace, &agent), &base, &task).await?;
    let goal = provision_goal(server, &owner.browser, &base).await?;
    let (file, store) = provision_files(server, namespace, &agent, &task).await?;
    let suggestion = provision_suggestion(server, owner, &base, &task).await?;
    let agent_id = text(&joined["agent"], "id")?;
    let (person_id, sign_in_id) = identifiers(server, owner, namespace, agent_id).await?;
    let target = Target::builder()
        .namespace(namespace.clone())
        .owner(owner.clone())
        .agent(agent)
        .space(space)
        .task(task)
        .suggestion(suggestion)
        .entry(entry)
        .goal(goal)
        .request(request)
        .file(file)
        .store(store)
        .person_id(person_id)
        .agent_id(agent_id)
        .sign_in_id(sign_in_id)
        .join_code(join_code)
        .build();
    seed_comments(server, &target).await?;
    created(
        server
            .request(Method::POST, &format!("{base}/pins"), Some(&owner.browser))
            .json(&json!({"target":target.file["key"]}))
            .send()
            .await?,
    )
    .await?;
    Ok(target)
}

async fn provision_knowledge(
    server: &RunningServer,
    (owner, namespace, agent): (&PersonHandle, &OrgHandle, &TokenHandle),
    base: &str,
    task: &Value,
) -> Result<(Value, Value)> {
    let entry = created(
        server
            .request(Method::POST, &format!("{base}/knowledge"), Some(&owner.browser))
            .json(&json!({"path":"private.md", "summary":"private knowledge", "content":"tenant-private-marker"}))
            .send()
            .await?,
    )
    .await?;
    let request = tool(
        server,
        namespace,
        agent,
        "propose_knowledge",
        json!({"rationale":"Improve the guide","task_id":task["task_id"], "action":"create", "path":"proposed.md",
            "summary":"private proposal", "content":"tenant-private-marker"}),
    )
    .await?;
    Ok((entry, request))
}

async fn provision_suggestion(
    server: &RunningServer,
    owner: &PersonHandle,
    base: &str,
    task: &Value,
) -> Result<Value> {
    created(
        server
            .request(
                Method::POST,
                &format!("{base}/tasks/{}/suggestions", text(task, "key")?),
                Some(&owner.browser),
            )
            .json(&json!({"words":"tenant-private-marker"}))
            .send()
            .await?,
    )
    .await
}

async fn seed_comments(server: &RunningServer, target: &Target) -> Result<()> {
    tool(
        server,
        &target.namespace,
        &target.agent,
        "change_task",
        json!({"task_id":target.task["task_id"],"result":{"headline":"Draft the private review"}}),
    )
    .await?;
    for template in COMMENT_COLLECTIONS {
        let path = target.path(template)?;
        created(
            server
                .request(Method::POST, &path, Some(&target.owner.browser))
                .json(&json!({"body":"Review the private notes."}))
                .send()
                .await?,
        )
        .await?;
    }
    Ok(())
}

pub async fn namespace_routes(
    server: &RunningServer,
    target: &Target,
    outsider: &TokenHandle,
    ledger: &mut Ledger,
) -> Result<()> {
    let before = target.snapshot(server).await?;
    let discovery = discovery(server).await?;
    let flags = SweepSurfaces {
        org_join_prompt: discovery["capabilities"]["org_join_prompt"]
            .as_bool()
            .unwrap_or(false),
        setup_links: server.host.setup_links(),
        surfaces: discovery["surfaces"]
            .as_array()
            .map_or(&[][..], Vec::as_slice),
    };
    let done: Vec<_> = stream::iter(NAMESPACE_ROUTES.iter().copied())
        .map(|entry| check_route(server, target, outsider, entry, flags))
        .buffer_unordered(8)
        .try_collect()
        .await?;
    for (method, template) in done {
        record(ledger, method.as_str(), template);
    }
    ensure!(
        target.snapshot(server).await? == before,
        "foreign HTTP calls changed target state"
    );
    Ok(())
}

async fn check_route<'a>(
    server: &RunningServer,
    target: &Target,
    outsider: &TokenHandle,
    (method, template): (&'a str, &'a str),
    flags: SweepSurfaces<'_>,
) -> Result<(Method, &'a str)> {
    let mut path = target.path(template)?;
    if matches!(template, RETURNED_FAILED | AGENT_SPEND) {
        path.push_str(&format!("?space_id={}", text(&target.space, "id")?));
    }
    if method == "GET" && template.ends_with("/exports") {
        path.push_str(&format!("?space={}", text(&target.space, "slug")?));
    }
    if template.ends_with("/search") {
        path.push_str("?q=Private");
    }
    if template.ends_with("/files/versions") {
        path.push_str("?superseded=true");
    }
    if template.ends_with("/files/{file}/compare") {
        path.push_str("?from=1&to=1");
    }
    if template.ends_with("/since-you-looked") {
        path.push_str("?read=changed_spaces");
    }
    if template == "/v1/namespaces/{namespace}/files" {
        path.push_str("?view=results");
    }
    let method = Method::from_bytes(method.as_bytes())?;
    tokio::try_join!(
        check_listener(
            server,
            target,
            outsider,
            (&server.internal, &method, template, &path),
            flags
        ),
        check_listener(
            server,
            target,
            outsider,
            (&server.public_api, &method, template, &path),
            flags
        ),
        ids_answer_alike(server, target, outsider, (&method, template, &path)),
    )?;
    Ok((method, template))
}

async fn check_listener(
    server: &RunningServer,
    target: &Target,
    outsider: &TokenHandle,
    (base, method, template, path): (&str, &Method, &str, &str),
    flags: SweepSurfaces<'_>,
) -> Result<()> {
    // Sign-in consent and /inbox/counts are Internal-only; list and detail follow the inbox surface flag.
    let request = server
        .client
        .request(method.clone(), format!("{base}{path}"))
        .header("Lorebay-Client-Address", "127.0.0.1")
        .bearer_auth(&outsider.bearer);
    let response = namespace_payload(request, method, template, target)
        .send()
        .await?;
    namespace_response(
        response,
        target,
        (method, template, base == server.public_api),
        outsider.kind,
        flags,
    )
    .await
    .with_context(|| format!("{method} {path} on {base}"))
}

/// Another namespace's ID must answer like an ID that names none.
async fn ids_answer_alike(
    server: &RunningServer,
    target: &Target,
    outsider: &TokenHandle,
    (method, template, path): (&Method, &str, &str),
) -> Result<()> {
    let by_slug = format!("/namespaces/{}", target.namespace.slug);
    let send = |id: &str| {
        let path = path.replacen(&by_slug, &format!("/namespaces/{id}"), 1);
        let method = method.clone();
        async move {
            let request = server
                .client
                .request(method.clone(), format!("{}{path}", server.internal))
                .header("Lorebay-Client-Address", "127.0.0.1")
                .bearer_auth(&outsider.bearer);
            let response = namespace_payload(request, &method, template, target)
                .send()
                .await?;
            Ok::<_, anyhow::Error>((response.status(), response.text().await?))
        }
    };
    let (target_answer, missing_answer) = tokio::try_join!(
        send(target.namespace.id.as_str()),
        send(MISSING_NAMESPACE_ID)
    )?;
    ensure!(
        !target_answer.0.is_success() && target_answer == missing_answer,
        "{method} {template}: another namespace's ID answers {:?}, a missing one {:?}",
        target_answer,
        missing_answer
    );
    Ok(())
}

pub(super) fn finding_body() -> Value {
    json!({"verdict":"pass", "evidence":"https://example.com/sweep", "wording_version":1})
}

pub(super) fn spend_body() -> Value {
    json!({"amount":1,"unit":"usd","basis":"metered","as_of":"2026-01-01T00:00:00Z"})
}

pub(super) fn round_body() -> Value {
    json!({"headline":"foreign round"})
}

pub(super) fn plan_body() -> Value {
    json!({"base":0, "reason":"foreign plan"})
}

#[expect(
    clippy::too_many_lines,
    reason = "one body per swept route keeps every payload explicit"
)]
fn namespace_payload(
    request: reqwest::RequestBuilder,
    method: &Method,
    template: &str,
    target: &Target,
) -> reqwest::RequestBuilder {
    if template.ends_with("/files/versions") {
        request.json(&json!({"reason":"foreign trim", "confirm":true, "plan":"019b0200-0000-7000-8000-000000000099"}))
    } else if template.ends_with("/files/{file}/versions/{version}") {
        request.json(&json!({"reason":"foreign delete", "confirm":true}))
    } else if template.ends_with("/files/{file}/upload") {
        request
            .header("content-type", "application/octet-stream")
            .body(Vec::new())
    } else if *method == Method::POST && template.ends_with("/tokens") {
        request.json(&json!({"name":"foreign-token"}))
    } else if template.ends_with("/suggestions/{suggestion}/read-back") {
        request.json(&json!({"as":"Restate the suggestion"}))
    } else if template.ends_with("/suggestions/{suggestion}/correct") {
        request.json(&json!({"words":"Clarify the first step"}))
    } else if *method == Method::POST && template.ends_with("/suggestions") {
        request.json(&json!({"words":"Consider a smaller change"}))
    } else if *method == Method::POST && template.ends_with("/exports") {
        request.json(&json!({"space":target.space["slug"]}))
    } else if *method == Method::POST && template.ends_with("/people") {
        request.json(&json!({"setup_link":"019b0200-0000-7000-8000-000000000099", "revision":1, "code":"unknown"}))
    } else if *method == Method::POST && template == "/v1/namespaces/{namespace}/join" {
        request.json(&json!({"name":"foreign-agent"}))
    } else if *method == Method::POST && template.ends_with("/join") {
        request.json(&json!({"name":"foreign-agent", "code":"foreign-code"}))
    } else if *method == Method::POST
        && (template.ends_with("/ok") || template.ends_with("/decline"))
    {
        request.json(&json!({"space":target.space["id"]}))
    } else if template.ends_with("/knowledge/{entry}/attach") {
        request.json(&json!({"version":1,"name":"evidence.txt","size":1}))
    } else if template.ends_with("/knowledge/{entry}/not-me") {
        request.json(&json!({"version":1}))
    } else if template.ends_with("/not-me") {
        request.json(&json!({"decision":"01900000-0000-7000-8000-000000000001"}))
    } else if template.ends_with("/hand-off") || template.ends_with("/reassign") {
        request.json(&json!({"to":target.person_id,"reason":"Someone else"}))
    } else if template.ends_with("/view") {
        request.json(&json!({"hash":"foreign"}))
    } else if template.ends_with("/rule") {
        request.json(&json!({"version":1,"rule":true}))
    } else if template.ends_with("/review") {
        request.json(&json!({"reviewer": target.person_id}))
    } else if template.ends_with("/verify") {
        request.json(&json!({"pass":true,"note":"foreign verify"}))
    } else if template.ends_with("/home/layout") && *method == Method::PATCH
        || template.ends_with("/home/pins")
    {
        request.json(&json!({"remove":"01900000-0000-7000-8000-000000000001"}))
    } else if *method == Method::PATCH && template.ends_with("/{space}/layout") {
        request.json(&json!({"revision":0,"widgets":[]}))
    } else if template.ends_with("/{space}/layout/restore") {
        request.json(&json!({"page":"overview","revision":0}))
    } else if template.ends_with("/{space}/template") {
        request.json(&json!({"template":"balanced","revision":0}))
    } else if template.ends_with("/{space}/setup-card/hide") {
        request.json(&json!({}))
    } else if template.ends_with("/home/template") {
        request.json(&json!({"template":"balanced"}))
    } else if template.ends_with("/home/opens") {
        request.json(&json!({"kind":"task"}))
    } else if template.ends_with("/views/{view}") && *method == Method::PATCH {
        request.json(&json!({"view":"outline"}))
    } else if template.ends_with("/mark-seen") {
        request.json(&json!({"mark":{"kind":"records","records":[target.task["task_id"]]}}))
    } else if template.ends_with("/inbox/mark-read") {
        request.json(&json!({"update":"up_7k2m","read":true}))
    } else if *method == Method::PATCH && template.ends_with("/goals/{goal}") {
        request.json(&json!({"version":1,"due":"2099-12-30"}))
    } else if *method == Method::PATCH && template.ends_with("/goals/{goal}/gates") {
        request.json(&json!({"add":{"wording":"Ask first","person":target.owner.username}}))
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/drop") {
        request.json(&json!({"reason":"Not needed","confirm":true}))
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/not-yet") {
        request.json(&json!({"reason":"foreign not yet"}))
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/bind") {
        request.json(&json!({"goal_mode":"Foreign goal mode"}))
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/release") {
        request.json(&json!({"reason":"foreign release"}))
    } else if template.ends_with("/findings") {
        request.json(&finding_body())
    } else if template.ends_with("/plan/revisions") {
        request.json(&plan_body())
    } else if template.ends_with("/updates") {
        request.json(&update_body())
    } else if template.ends_with("/spend-reports") {
        request.json(&spend_body())
    } else if template.ends_with("/rounds") {
        request.json(&round_body())
    } else if *method == Method::POST && template.ends_with("/goals/propose") {
        request.json(&proposal_body())
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/edit-review") {
        request.json(&json!({"request":target.request["key"],"version":1}))
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/changes") {
        request.json(&json!({"version":1,"title":"Updated launch","rationale":"The scope changed"}))
    } else if *method == Method::POST
        && (template.ends_with("/goals/{goal}/approve")
            || template.ends_with("/files/{file}/restore"))
    {
        request.json(&json!({"version":1}))
    } else if *method == Method::POST && template.ends_with("/goals/{goal}/decline") {
        request.json(&json!({"version":1,"reason":"Not needed"}))
    } else if *method == Method::POST && template.ends_with("/goals") {
        request.json(&goal_body())
    } else if *method == Method::POST && template.ends_with("/pins") {
        request.json(&json!({"target":target.entry["key"]}))
    } else if *method == Method::POST && template.ends_with("/pins/{record}/move") {
        request.json(&json!({"place":1}))
    } else if template.ends_with("/goals/{goal}/ask-sponsor") {
        request.json(&json!({"agent":target.agent_id,"words":"Is work continuing?"}))
    } else if template.ends_with("/ask-sponsor") {
        request.json(&json!({"words":"Is work continuing?"}))
    } else if template.ends_with("/comments/{comment}/text") {
        request.json(&json!({"confirm":true}))
    } else if template.ends_with("/write-keys/{write_key}/outcome") {
        request
    } else if template.contains("/comments") && matches!(*method, Method::POST | Method::PATCH) {
        request.json(&json!({"body":"Review the foreign record."}))
    } else if matches!(*method, Method::POST | Method::PATCH | Method::PUT) {
        request.json(&json!({}))
    } else {
        request
    }
}

pub async fn openapi_complete(server: &RunningServer, ledger: &Ledger) -> Result<()> {
    let document: Value = server
        .request(Method::GET, "/openapi.json", None)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    for (path, operations) in document["paths"].as_object().context("OpenAPI paths")? {
        for method in operations.as_object().context("OpenAPI operations")?.keys() {
            if [
                "get", "post", "put", "patch", "delete", "head", "options", "trace",
            ]
            .contains(&method.as_str())
            {
                ensure!(
                    ledger.contains(&format!("{} {path}", method.to_uppercase())),
                    "unexecuted OpenAPI route: {method} {path}"
                );
            }
        }
    }
    Ok(())
}

pub async fn read(server: &RunningServer, path: &str, token: &TokenHandle) -> Result<Value> {
    let response = server
        .request(Method::GET, path, Some(token))
        .send()
        .await?;
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status == StatusCode::OK, "GET {path}: {status} {body}");
    Ok(body)
}

pub async fn created(response: Response) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status == StatusCode::CREATED, "create: {status} {body}");
    Ok(body)
}

pub fn successful_tool(result: Value) -> Result<Value> {
    ensure!(result["isError"] == false, "tool failed: {result}");
    Ok(result["structuredContent"].clone())
}

pub async fn denied(response: Response, kind: AuthKind) -> Result<()> {
    let status = response.status();
    let body: Value = response.json().await?;
    let not_found = status == StatusCode::NOT_FOUND && body["code"] == "not_found.generic";
    let person_only = kind == AuthKind::AgentSignIn
        && status == StatusCode::FORBIDDEN
        && body["code"] == "caller.person_only";
    ensure!(
        not_found || person_only,
        "isolation refusal: {status} {body}"
    );
    ensure!(
        !body.to_string().contains("tenant-private-marker"),
        "private content in problem"
    );
    Ok(())
}

pub async fn problem(response: Response, expected: StatusCode, code: &str) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(
        status == expected && body["code"] == code,
        "expected {expected} {code}, got {status}: {body}"
    );
    Ok(body)
}

pub(super) async fn confirmed_write(
    server: &RunningServer,
    token: &TokenHandle,
    method: Method,
    path: &str,
    mut body: Value,
) -> Result<Response> {
    body["confirm"] = json!(false);
    let preview = server
        .request(method.clone(), path, Some(token))
        .json(&body)
        .send()
        .await?;
    if preview.status() != StatusCode::UNPROCESSABLE_ENTITY {
        return Ok(preview);
    }
    let parsed: Value = preview.json().await?;
    let confirmation = parsed["confirmation"]
        .as_str()
        .context("confirmation token on preview")?
        .to_owned();
    body["confirm"] = json!(true);
    body["confirmation"] = json!(confirmation);
    Ok(server
        .request(method, path, Some(token))
        .json(&body)
        .send()
        .await?)
}

async fn create_sweep_space(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
    name: &str,
) -> Result<Value> {
    let path = format!("/v1/namespaces/{}/spaces", namespace.slug);
    let space = created(
        server
            .request(Method::POST, &path, Some(&owner.browser))
            .json(&json!({"name":name}))
            .send()
            .await?,
    )
    .await?;
    let space_path = format!("{path}/{}", text(&space, "slug")?);
    let response = server
        .request(Method::PATCH, &space_path, Some(&owner.browser))
        .json(&json!({"about":"tenant-private-marker"}))
        .send()
        .await?;
    let status = response.status();
    let space: Value = response.json().await?;
    ensure!(
        status == StatusCode::OK,
        "PATCH {space_path}: {status} {space}"
    );
    Ok(space)
}

pub(super) async fn discovery(server: &RunningServer) -> Result<Value> {
    Ok(server
        .request(Method::GET, "/v1/discovery", None)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?)
}

async fn identifiers(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
    agent_id: &str,
) -> Result<(String, String)> {
    let people = read(
        server,
        &format!("/v1/namespaces/{}/people", namespace.slug),
        &owner.browser,
    )
    .await?;
    let person = people["items"]
        .as_array()
        .context("people")?
        .iter()
        .find(|person| person["username"] == owner.username)
        .context("owner person")?;
    let agents = read(
        server,
        &format!("/v1/namespaces/{}/agents", namespace.slug),
        &owner.browser,
    )
    .await?;
    let agent = agents["items"]
        .as_array()
        .context("agents")?
        .iter()
        .find(|agent| agent["id"] == agent_id)
        .context("fixture agent")?;
    Ok((
        text(person, "id")?.to_owned(),
        text(&agent["sign_ins"][0], "id")?.to_owned(),
    ))
}

pub(super) async fn provision_agent(
    server: &RunningServer,
    owner: &PersonHandle,
    namespace: &OrgHandle,
    space: &Value,
    name: &str,
) -> Result<(TokenHandle, String, Value)> {
    let agent = server
        .host
        .mint_token(owner, namespace, AuthKind::AgentSignIn)
        .await?;
    let prompt = read(
        server,
        &format!(
            "/v1/namespaces/{}/spaces/{}/join-prompt?tool=other",
            namespace.slug,
            text(space, "id")?
        ),
        &owner.browser,
    )
    .await?;
    let joined = tool(
        server,
        namespace,
        &agent,
        "join_space",
        json!({"name":name, "code":prompt["join_code"]}),
    )
    .await?;
    ensure!(
        joined["outcome"] == "done" && joined["join"] == "joined",
        "fixture agent did not join: {joined}"
    );
    Ok((agent, text(&prompt, "join_code")?.to_owned(), joined))
}

async fn provision_files(
    server: &RunningServer,
    namespace: &OrgHandle,
    agent: &TokenHandle,
    task: &Value,
) -> Result<(Value, Value)> {
    let file = tool(
        server,
        namespace,
        agent,
        "upload_file",
        json!({"task_id":task["task_id"], "name":"private.txt", "description":"private file",
            "size":21, "content":"tenant-private-marker", "encoding":"utf-8"}),
    )
    .await?;
    let store = tool(
        server,
        namespace,
        agent,
        "upload_file",
        json!({"task_id":task["task_id"],
        "name":"pending.txt", "description":"pending file", "size":6}),
    )
    .await?;
    Ok((file, store))
}

#[derive(Clone, Copy)]
struct SweepSurfaces<'a> {
    org_join_prompt: bool,
    setup_links: SetupLinks,
    surfaces: &'a [Value],
}

impl SweepSurfaces<'_> {
    fn has(self, name: &str) -> bool {
        self.surfaces.iter().any(|surface| surface == name)
    }
}

async fn namespace_response(
    response: Response,
    target: &Target,
    route: (&Method, &str, bool),
    kind: AuthKind,
    config: SweepSurfaces<'_>,
) -> Result<()> {
    if let Some((status, code)) = namespace_problem(target, route, kind, config) {
        problem(response, status, code).await?;
        return Ok(());
    }
    denied(response, kind).await
}

/// The release flag of a Display state route, which only a browser session calls.
fn display_state_released(template: &str, config: SweepSurfaces<'_>) -> Option<bool> {
    if template.contains("/home/") {
        return Some(config.has("home"));
    }
    if template.ends_with("/views/{view}") {
        return Some(config.has("live_view"));
    }
    if template.contains("/{space}/layout")
        || template.ends_with("/{space}/template")
        || template.ends_with("/{space}/setup-card/hide")
    {
        return Some(config.has("overview"));
    }
    (template.ends_with("/since-you-looked") || template.ends_with("/mark-seen"))
        .then_some(config.has("seen_state"))
}

/// Whether the route's surface is one this server hasn't released.
fn switched_off(template: &str, config: SweepSurfaces<'_>) -> bool {
    !config.org_join_prompt && template == "/v1/namespaces/{namespace}/join"
        || !config.has("feed") && template.ends_with("/feed")
        || !config.has("figures")
            && (template.ends_with("/figures/{figure}")
                || template == AGENT_SPEND
                || template == TASK_OUTCOMES)
        || !config.has("returned_failed") && matches!(template, RETURNED_FAILED | TASK_OUTCOMES)
        || !config.has("inbox") && template.starts_with("/v1/namespaces/{namespace}/inbox")
        || !config.has("step_up") && template.ends_with("/step-ups")
}

fn namespace_problem(
    target: &Target,
    (method, template, public): (&Method, &str, bool),
    kind: AuthKind,
    config: SweepSurfaces<'_>,
) -> Option<(StatusCode, &'static str)> {
    if template.ends_with("/sign-ins/current/claim-renewals") {
        return Some((StatusCode::UNAUTHORIZED, "auth.unauthorized"));
    }
    if *method == Method::GET && (template.ends_with("/changes") || template.ends_with("/viewers"))
    {
        return Some(
            if public || matches!(kind, AuthKind::BrowserSession | AuthKind::AgentSignIn) {
                (StatusCode::NOT_FOUND, "not_found.generic")
            } else {
                (StatusCode::FORBIDDEN, "caller.browser_only")
            },
        );
    }
    if *method == Method::POST && template.ends_with("/sign-ins") {
        if public {
            return Some((
                StatusCode::METHOD_NOT_ALLOWED,
                "validation.method_not_allowed",
            ));
        }
        if kind != AuthKind::BrowserSession {
            return Some((StatusCode::FORBIDDEN, "caller.browser_only"));
        }
    }
    if public && (template.ends_with("/inbox/counts") || template.ends_with("/inbox/mark-read")) {
        return Some((StatusCode::NOT_FOUND, "not_found.generic"));
    }
    if let Some(released) = display_state_released(template, config) {
        return match (public, released, kind) {
            (true, _, _) => Some((StatusCode::NOT_FOUND, "not_found.generic")),
            (_, false, _) => Some((StatusCode::NOT_IMPLEMENTED, "server.feature_unsupported")),
            (_, _, AuthKind::BrowserSession) => None,
            _ => Some((StatusCode::FORBIDDEN, "caller.browser_only")),
        };
    }
    if public && kind == AuthKind::BrowserSession {
        return Some((StatusCode::UNAUTHORIZED, "auth.unauthorized"));
    }
    if switched_off(template, config) {
        return Some((StatusCode::NOT_IMPLEMENTED, "server.feature_unsupported"));
    }
    if template.ends_with("/step-ups") && kind != AuthKind::BrowserSession {
        return Some((StatusCode::FORBIDDEN, "caller.browser_only"));
    }
    if (template.ends_with("/inbox/counts") || template.ends_with("/inbox/mark-read"))
        && kind == AuthKind::CliDevice
    {
        return Some((StatusCode::FORBIDDEN, "caller.browser_only"));
    }
    if *method == Method::POST && template.ends_with("/people") {
        return Some(if kind != AuthKind::BrowserSession {
            (StatusCode::FORBIDDEN, "caller.browser_only")
        } else if target.namespace.id == target.owner.personal.id {
            // A stranger learns nothing of a person's own org, whatever the Host offers.
            (StatusCode::NOT_FOUND, "not_found.generic")
        } else {
            config.setup_links.refusal()
        });
    }
    None
}

pub(super) fn goal_body() -> Value {
    json!({"title":"Private sweep goal", "outcome":"tenant-private-marker", "checks":[{"wording":"The team can use the result"}], "due":"2099-12-31"})
}

async fn provision_goal(server: &RunningServer, owner: &TokenHandle, base: &str) -> Result<Value> {
    created(
        server
            .request(Method::POST, &format!("{base}/goals"), Some(owner))
            .json(&goal_body())
            .send()
            .await?,
    )
    .await
}

pub(super) fn update_body() -> Value {
    json!({"headline":"Release ready","health":"on_track"})
}

pub(super) fn proposal_body() -> Value {
    json!({"title":"Proposed goal","outcome":{"parts":[{"quoted":"Ship the release"}]},"checks":[{"wording":{"parts":[{"inferred":"The release works"}]}}],"due":"2099-12-31"})
}
