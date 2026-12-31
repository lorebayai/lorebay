use std::io::{self, IsTerminal, Write};
use std::slice;

use lorebay_types::PERSONAL_CONTEXT_DISCLOSURE;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::{ContextCommand, ContextTextOptions, OutputMode};
use crate::constants::{
    CLI_CONNECTION, CODE, CONTEXT_CHANGED, CONTEXT_GROUP, CONTEXT_PATH, KNOWLEDGE_PATH_TAKEN,
    VALIDATION_FAILED,
};
use crate::credentials::{CachedSpace, PrivateContextOp, PrivateWriteIndex, Store};
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Outcome, Render};
use crate::writes::WriteKey;

use super::{content, display_time, person_requests, spaces};

pub(super) async fn run(
    command: ContextCommand,
    store: &Store,
    mode: OutputMode,
) -> Result<Outcome> {
    match command {
        ContextCommand::Approve {
            proposal,
            space,
            revision,
        } => approve(store, space.as_deref(), proposal, revision, mode).await,
        ContextCommand::Decline {
            proposal,
            space,
            revision,
        } => decline(store, space.as_deref(), proposal, revision).await,
        ContextCommand::Delete {
            space,
            revision,
            yes,
        } => delete(store, space.as_deref(), revision, yes, mode).await,
        ContextCommand::Propose {
            space,
            revision,
            input,
        } => propose(store, space.as_deref(), revision, input).await,
        ContextCommand::ProposeKnowledge {
            lines,
            path,
            summary,
            space,
            revision,
            yes,
        } => {
            propose_knowledge(
                store,
                (space.as_deref(), revision),
                (lines, path, summary),
                (yes, mode),
            )
            .await
        }
        ContextCommand::Set {
            space,
            revision,
            input,
            proposal,
        } => set(store, (space.as_deref(), revision, proposal), input, mode).await,
        ContextCommand::Show { space } => show(store, space.as_deref()).await,
    }
}

#[derive(Clone, Debug)]
struct ContextText(String);

impl Render for ContextText {
    fn human(&self) -> String {
        self.0.clone()
    }
}

async fn show(store: &Store, space: Option<&str>) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[CONTEXT_PATH])?,
            None,
        )
        .await?;
    let cached = ensure_cached_space(&space).await?;
    let rendered = render_show(&space_label(&space, &cached), &body);
    Ok(Outcome::new(body, ContextText(rendered)))
}

async fn set(
    store: &Store,
    (space, revision, proposal): (Option<&str>, Uuid, Option<Uuid>),
    input: ContextTextOptions,
    mode: OutputMode,
) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let text = content::read_private(input.text, input.body_file)?;
    let cached = ensure_cached_space(&space).await?;
    if matches!(mode, OutputMode::Human) {
        output::hint(PERSONAL_CONTEXT_DISCLOSURE)?;
    }
    let mut request = json!({
        "revision": revision.to_string(),
        "text": text,
    });
    if let Some(proposal_id) = proposal {
        request["proposal_id"] = json!(proposal_id.to_string());
    }
    let index = private_index(PrivateContextOp::Set, &cached, revision, proposal);
    let body = Http::for_session(&space.session)?
        .authorized_private_write(
            &space.session,
            (Method::POST, &space.path(&[CONTEXT_PATH])?),
            Some(&request),
            index,
        )
        .await?;
    if is_replayed(&body) {
        return Ok(repeat_outcome(body));
    }
    let verb = if body["changed"].as_bool() == Some(false) {
        "unchanged"
    } else {
        "saved"
    };
    let label = space_label(&space, &cached);
    let next_rev = body["revision"].as_str().unwrap_or_default();
    let message = format!(
        "Personal context {verb} in {}.\nRevision {}",
        output::safe(&label),
        output::safe(next_rev)
    );
    Ok(Outcome::new(body, ContextText(message)))
}

async fn delete(
    store: &Store,
    space: Option<&str>,
    revision: Uuid,
    yes: bool,
    mode: OutputMode,
) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let (space, _) = super::pin_target(&http, &space, None).await?;
    let cached = ensure_cached_space(&space).await?;
    let path = space.path(&[CONTEXT_PATH])?;
    let index = private_index(PrivateContextOp::Delete, &cached, revision, None);
    let preview = preview_delete(&http, &space, &path, (revision, &index)).await?;
    if let Some(preview) = preview {
        print_delete_preview(&preview, mode, yes)?;
        confirm_or_preview(
            "Delete",
            &format!("Personal context in {}", space_label(&space, &cached)),
            preview,
            yes,
            mode,
        )?;
    }
    let body = http
        .authorized_private_write(
            &space.session,
            (Method::DELETE, &path),
            Some(&json!({"revision": revision.to_string(), "confirm": true})),
            index,
        )
        .await?;
    if is_replayed(&body) {
        return Ok(repeat_outcome(body));
    }
    Ok(Outcome::completion_with_body(
        body,
        "Personal context deleted.",
    ))
}

async fn preview_delete(
    http: &Http,
    space: &Space,
    path: &str,
    (revision, index): (Uuid, &PrivateWriteIndex),
) -> Result<Option<Value>> {
    match http
        .authorized_without_key(
            &space.session,
            Method::DELETE,
            path,
            Some(&json!({"revision": revision.to_string(), "confirm": false})),
        )
        .await
    {
        Err(Failure::Server { body, .. })
            if body[CODE] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Ok(Some(body["preview"].clone()))
        }
        Err(Failure::Server { body, .. })
            if body[CODE] == CONTEXT_CHANGED
                && WriteKey::has_private_pending(
                    &space.session.store,
                    &space.session.sign_in,
                    index,
                )
                .await? =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
        Ok(_) => Err(missing_preview()),
    }
}

async fn propose(
    store: &Store,
    space: Option<&str>,
    revision: Uuid,
    input: ContextTextOptions,
) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let text = content::read_private(input.text, input.body_file)?;
    let cached = ensure_cached_space(&space).await?;
    let index = private_index(PrivateContextOp::Propose, &cached, revision, None);
    let body = Http::for_session(&space.session)?
        .authorized_private_write(
            &space.session,
            (Method::POST, &space.path(&[CONTEXT_PATH, "proposals"])?),
            Some(&json!({"revision": revision.to_string(), "text": text})),
            index,
        )
        .await?;
    if is_replayed(&body) {
        return Ok(repeat_outcome(body));
    }
    let agent = body["proposal"]["writer"]["name"]
        .as_str()
        .unwrap_or("An agent");
    let proposal_id = body["proposal"]["id"].as_str().unwrap_or_default();
    let next_rev = body["revision"].as_str().unwrap_or_default();
    let label = space_label(&space, &cached);
    let text = format!(
        "{} suggests this Personal context in {}. Nothing has been saved.\nProposal {}\nRevision {}",
        output::safe(agent),
        output::safe(&label),
        output::safe(proposal_id),
        output::safe(next_rev)
    );
    Ok(Outcome::new(body, ContextText(text)))
}

async fn approve(
    store: &Store,
    space: Option<&str>,
    proposal: Uuid,
    revision: Uuid,
    mode: OutputMode,
) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let cached = ensure_cached_space(&space).await?;
    if matches!(mode, OutputMode::Human) {
        output::hint(PERSONAL_CONTEXT_DISCLOSURE)?;
    }
    let index = private_index(PrivateContextOp::Approve, &cached, revision, Some(proposal));
    let proposal_str = proposal.to_string();
    let path = space.path(&[CONTEXT_PATH, "proposals", &proposal_str, "approve"])?;
    let body = Http::for_session(&space.session)?
        .authorized_private_write(
            &space.session,
            (Method::POST, &path),
            Some(&json!({"revision": revision.to_string()})),
            index,
        )
        .await?;
    if is_replayed(&body) {
        return Ok(repeat_outcome(body));
    }
    let approver = body["approved_by"]["name"].as_str().unwrap_or("A person");
    let agent = body["writer"]["name"].as_str().unwrap_or("an agent");
    let label = space_label(&space, &cached);
    let sentence = format!("{approver} approved {agent}'s Personal context in {label}.");
    Ok(Outcome::sentence(body, sentence))
}

async fn decline(
    store: &Store,
    space: Option<&str>,
    proposal: Uuid,
    revision: Uuid,
) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let cached = ensure_cached_space(&space).await?;
    let index = private_index(PrivateContextOp::Decline, &cached, revision, Some(proposal));
    let proposal_str = proposal.to_string();
    let path = space.path(&[CONTEXT_PATH, "proposals", &proposal_str, "decline"])?;
    let body = Http::for_session(&space.session)?
        .authorized_private_write(
            &space.session,
            (Method::POST, &path),
            Some(&json!({"revision": revision.to_string()})),
            index,
        )
        .await?;
    if is_replayed(&body) {
        return Ok(repeat_outcome(body));
    }
    Ok(Outcome::completion_with_body(
        body,
        "Private proposal declined. Personal context unchanged.",
    ))
}

async fn propose_knowledge(
    store: &Store,
    (space, revision): (Option<&str>, Uuid),
    (lines, path, summary): ((i64, i64), String, String),
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let space = Space::required(store, space, CONTEXT_GROUP).await?;
    let http = Http::for_session(&space.session)?;
    let space = super::pin_space_for_retry(&http, &space).await?;
    let url_path = space.path(&[CONTEXT_PATH, "propose"])?;
    let mut body = json!({
        "revision": revision.to_string(),
        "first_line": lines.0,
        "last_line": lines.1,
        "path": path,
        "summary": summary,
        "confirm": false,
    });
    if let Some(preview) = preview_share(&http, &space, &url_path, &body).await? {
        print_share_preview(&preview, mode, yes)?;
        confirm_or_preview(
            "Share",
            &format!("{path} in {}", space.slug),
            preview,
            yes,
            mode,
        )?;
    }
    body["confirm"] = json!(true);
    let response = http
        .authorized_input(&space.session, (Method::POST, &url_path), Some(&body), None)
        .await?;
    Ok(person_requests::request_outcome(response).with_human_footer(
        "Your Personal context is unchanged. Use lorebay context set or delete to remove those lines."
            .to_owned(),
    ))
}

async fn preview_share(
    http: &Http,
    space: &Space,
    url_path: &str,
    body: &Value,
) -> Result<Option<Value>> {
    match http
        .authorized_without_key(&space.session, Method::POST, url_path, Some(body))
        .await
    {
        Err(Failure::Server { body, .. })
            if body[CODE] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Ok(Some(body["preview"].clone()))
        }
        Err(Failure::Server { body, .. })
            if body["status"] == 409
                && matches!(
                    body[CODE].as_str(),
                    Some(KNOWLEDGE_PATH_TAKEN | CONTEXT_CHANGED)
                )
                && WriteKey::has_pending(&space.session.store, &space.session.sign_in, None)
                    .await? =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
        Ok(_) => Err(missing_preview()),
    }
}

async fn ensure_cached_space(space: &Space) -> Result<CachedSpace> {
    if let Some(cached) = space
        .session
        .store
        .cached_space(space.session.sign_in.id, space.reference())?
    {
        return Ok(cached);
    }
    let body = Http::for_session(&space.session)?
        .authorized(&space.session, Method::GET, &space.path(&[])?, None)
        .await?;
    let cached = spaces::require_member_space(&body)?;
    space
        .session
        .store
        .cache_spaces(space.session.sign_in.id, slice::from_ref(&cached))
        .await?;
    Ok(cached)
}

fn private_index(
    subcommand: PrivateContextOp,
    cached: &CachedSpace,
    revision: Uuid,
    proposal_id: Option<Uuid>,
) -> PrivateWriteIndex {
    PrivateWriteIndex::builder()
        .subcommand(subcommand)
        .namespace_id(cached.namespace_id)
        .space_id(cached.space_id)
        .revision(revision)
        .proposal_id(proposal_id)
        .build()
}

fn space_label(space: &Space, cached: &CachedSpace) -> String {
    cached
        .space_name
        .as_deref()
        .unwrap_or(&space.slug)
        .to_owned()
}

fn is_replayed(body: &Value) -> bool {
    body["replayed"].as_bool() == Some(true)
}

fn repeat_outcome(body: Value) -> Outcome {
    Outcome::sentence(body, "Already recorded. Read Personal context again.")
}

fn missing_preview() -> Failure {
    Failure::local(
        CLI_CONNECTION,
        "The server did not return a confirmation preview.",
    )
}

fn render_show(space_name: &str, body: &Value) -> String {
    let revision = body["revision"].as_str().unwrap_or_default();
    let mut lines = vec![
        format!("Personal context · {}", output::safe(space_name)),
        format!("Revision {}", output::safe(revision)),
    ];
    if let Some(text) = body["text"].as_str() {
        let writer = body["writer"]["name"].as_str().unwrap_or("a former member");
        let updated_at = display_time(&body["updated_at"]);
        let mut header = format!(
            "Last saved by {} · {}",
            output::safe(writer),
            output::safe(&updated_at)
        );
        if let Some(approver) = body["approved_by"]["name"].as_str() {
            header.push_str(&format!(" · approved by {}", output::safe(approver)));
        }
        lines.push(header);
        lines.push(output::multiline(text));
    } else {
        lines.push("No Personal context in this space.".to_owned());
    }
    for proposal in body["proposals"].as_array().into_iter().flatten() {
        let agent = proposal["writer"]["name"].as_str().unwrap_or("an agent");
        let id = proposal["id"].as_str().unwrap_or_default();
        let text = proposal["text"].as_str().unwrap_or_default();
        lines.push(String::new());
        lines.push(format!(
            "Proposed by {} · {}",
            output::safe(agent),
            output::safe(id)
        ));
        lines.push(output::multiline(text));
    }
    let disclosure = body["disclosure"]
        .as_str()
        .unwrap_or(PERSONAL_CONTEXT_DISCLOSURE);
    lines.push(String::new());
    lines.push(output::safe(disclosure));
    lines.join("\n")
}

fn emit_json_preview(preview: &Value, mode: OutputMode, yes: bool) -> Result<bool> {
    if !matches!(mode, OutputMode::Json) {
        return Ok(false);
    }
    if yes || io::stdin().is_terminal() {
        writeln!(io::stderr().lock(), "{}", json!({"preview": preview}))?;
    }
    Ok(true)
}

fn print_delete_preview(preview: &Value, mode: OutputMode, yes: bool) -> Result<()> {
    if emit_json_preview(preview, mode, yes)? {
        return Ok(());
    }
    for item in preview.as_array().into_iter().flatten() {
        if let Some(space) = item["space"].as_str() {
            output::hint(&format!("Space: {space}"))?;
        }
        if let Some(effect) = item["effect"].as_str() {
            output::hint(effect)?;
        }
    }
    Ok(())
}

fn print_share_preview(preview: &Value, mode: OutputMode, yes: bool) -> Result<()> {
    if emit_json_preview(preview, mode, yes)? {
        return Ok(());
    }
    for item in preview.as_array().into_iter().flatten() {
        for (label, key) in [
            ("Path", "path"),
            ("Name", "name"),
            ("Summary", "summary"),
            ("Audience", "audience"),
        ] {
            if let Some(value) = item[key].as_str() {
                output::hint(&format!("{label}: {value}"))?;
            }
        }
        if let Some(body) = item["body"].as_str() {
            output::hint("Body:")?;
            output::hint_multiline(body)?;
        }
        for removed in item["removed"].as_array().into_iter().flatten() {
            if let Some(line) = output::format_removed_item(removed) {
                output::hint(&line)?;
            }
        }
    }
    Ok(())
}

pub(super) fn confirm_or_preview(
    action: &str,
    target: &str,
    preview: Value,
    yes: bool,
    mode: OutputMode,
) -> Result<()> {
    if yes {
        return Ok(());
    }
    output::confirm(action, target).map_err(|error| {
        if matches!(mode, OutputMode::Json) {
            error.local_with_preview(preview)
        } else {
            error
        }
    })
}
