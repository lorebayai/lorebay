use std::io::{self, IsTerminal, Write};

use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::addressing::Space;
use crate::args::OutputMode;
use crate::constants::{
    CLI_CANCELLED, CLI_USAGE, KNOWLEDGE_CONFIRM_MISMATCH, KNOWLEDGE_GROUP, REQUEST_PREVIEW_CHANGED,
    VALIDATION_FAILED,
};
use crate::credentials::{Session, Store, WriteTarget};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::{self, Outcome};
use crate::writes::{WriteKey, bound_elsewhere};

use super::space_members::{PreviewRender, hint_preview_changed, render_member_preview};

pub(super) async fn erase(
    store: &Store,
    (supplied, entry, proposal): (Option<String>, Option<String>, Option<String>),
    (version, name): (Option<i64>, Option<String>),
    (yes, confirmation, mode): (bool, Option<String>, OutputMode),
) -> Result<Outcome> {
    let is_proposal = proposal.is_some();
    let (target, completion) = if is_proposal {
        ("proposal's target", "Proposal text erased.")
    } else {
        ("entry", "Knowledge erased.")
    };
    let view = PreviewRender {
        mode,
        agent_verb: "",
        render: render_member_preview,
    };
    if store.agent.is_some() {
        return erase_as_agent(
            store,
            (supplied, entry, proposal),
            (version, name),
            (target, completion),
        )
        .await;
    }
    erase_as_person(
        store,
        (supplied, entry, proposal),
        (version, name),
        (yes, confirmation, target, completion, view),
    )
    .await
}

async fn erase_as_person(
    store: &Store,
    (supplied, entry, proposal): (Option<String>, Option<String>, Option<String>),
    (version, name): (Option<i64>, Option<String>),
    (yes, confirmation, target, completion, view): (
        bool,
        Option<String>,
        &str,
        &'static str,
        PreviewRender,
    ),
) -> Result<Outcome> {
    let (space, path, target_id, entry) = erase_path_inner(
        store,
        supplied.as_deref(),
        (entry, proposal.clone(), version),
        false,
    )
    .await?;
    if let Some((write, saved)) =
        WriteKey::saved_with_target(&space.session.store, &space.session.sign_in, None).await?
    {
        return replay_saved_erase(&space.session, write, saved, completion, view).await;
    }
    let (space, path, target_id, entry) = match entry {
        Some(entry) if proposal.is_none() => {
            let (space, entry) = pinned(&space, &entry).await?;
            entry_erase_target(&space, &entry, version)?
        }
        _ => (space, path, target_id, entry),
    };
    let http = Http::for_session(&space.session)?;
    if let (Some(name_val), Some(token)) = (name.as_deref(), confirmation.as_deref()) {
        return erase_explicit(
            &http,
            &space,
            (target_id, &path, name_val, token),
            (target, completion),
            view,
        )
        .await;
    }
    let (preview, token) = read_preview(&http, &space.session, &path).await?;
    if yes || !io::stdin().is_terminal() {
        return Err(erase_needs_confirmation(
            view.mode,
            preview,
            token,
            name.is_none(),
        )?);
    }
    interactive_erase_loop(
        &http,
        &space,
        (target_id, &path, target, completion),
        (entry, preview, token),
        view,
    )
    .await
}

fn erase_needs_confirmation(
    mode: OutputMode,
    preview: Value,
    token: String,
    needs_name: bool,
) -> Result<Failure> {
    if !matches!(mode, OutputMode::Json) {
        super::space_members::print_preview(&preview, mode, false)?;
    }
    let message = if needs_name {
        format!("This needs confirming. Run it again with --name <name> --confirmation {token}")
    } else {
        format!("Confirm with --confirmation {token}")
    };
    Ok(Failure::local(CLI_CANCELLED, message).local_with_confirmation(preview, token))
}

async fn erase_as_agent(
    store: &Store,
    (supplied, entry, proposal): (Option<String>, Option<String>, Option<String>),
    (version, name): (Option<i64>, Option<String>),
    (target, completion): (&str, &'static str),
) -> Result<Outcome> {
    let (space, path, entry) =
        erase_path(store, supplied.as_deref(), (entry, proposal, version)).await?;
    let http = Http::for_session(&space.session)?;
    let name = resolve_agent_erase_name(&space, entry.as_deref(), name).await?;
    if name.is_empty() {
        return Err(confirm_mismatch_error(target));
    }
    let body = http
        .authorized(
            &space.session,
            Method::DELETE,
            &path,
            Some(&json!({"confirm": true, "name": name})),
        )
        .await?;
    Ok(Outcome::completion_with_body(body, completion).with_human_notice())
}

async fn replay_saved_erase(
    session: &Session,
    write: WriteKey,
    saved: WriteTarget,
    completion: &'static str,
    view: PreviewRender,
) -> Result<Outcome> {
    let path = saved.path.as_deref().ok_or_else(invalid_response)?;
    let saved_name = saved.label.as_deref().ok_or_else(invalid_response)?;
    let mut req = json!({"confirm": true, "name": saved_name});
    if let Some(tok) = saved.confirmation.as_deref() {
        req["confirmation"] = json!(tok);
    }
    let result = Http::for_session(session)?
        .authorized_keyed(session, (Method::DELETE, path), Some(&req), &write)
        .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(&session.store, exit).await?;
    hint_preview_changed(&result, view)?;
    let body = result?;
    Ok(Outcome::completion_with_body(body, completion).with_human_notice())
}

async fn erase_explicit(
    http: &Http,
    space: &Space,
    (target_id, path, name_val, token): (Uuid, &str, &str, &str),
    (target, completion): (&str, &'static str),
    view: PreviewRender,
) -> Result<Outcome> {
    if name_val.is_empty() {
        return Err(confirm_mismatch_error(target));
    }
    let write = WriteKey::begin_with_target(&space.session.store, &space.session.sign_in).await?;
    bind_erase_target(&write, &space.session, (target_id, path, token, name_val)).await?;
    let req = json!({"confirm": true, "name": name_val, "confirmation": token});
    let result = http
        .authorized_keyed(&space.session, (Method::DELETE, path), Some(&req), &write)
        .await;
    let exit = result.as_ref().err().map_or(0, Failure::exit_code);
    write.finish(&space.session.store, exit).await?;
    hint_preview_changed(&result, view)?;
    let body = result?;
    Ok(Outcome::completion_with_body(body, completion).with_human_notice())
}

async fn interactive_erase_loop(
    http: &Http,
    space: &Space,
    (target_id, path, target, completion): (Uuid, &str, &str, &'static str),
    (entry, mut preview, mut token): (Option<String>, Value, String),
    view: PreviewRender,
) -> Result<Outcome> {
    let prompt = if entry.is_none() {
        "Type the name of the entry this proposal targets to erase the proposal's text: "
    } else {
        "Type the entry's name to erase it: "
    };
    let mut write: Option<WriteKey> = None;
    loop {
        super::space_members::show_interactive_preview(&preview, &token, view)?;
        let typed = read_or_finish_erase_key(
            prompt,
            &mut write,
            &space.session.store,
            (&preview, &token, view.mode),
        )
        .await?;
        if typed.is_empty() {
            finish_erase_slot(&mut write, &space.session.store, 2).await?;
            return Err(confirm_mismatch_error(target));
        }
        let key = ensure_erase_key(
            &mut write,
            &space.session,
            (target_id, path, &token, &typed),
        )
        .await?;
        let req = json!({"confirm": true, "name": typed, "confirmation": token});
        match http
            .authorized_keyed(&space.session, (Method::DELETE, path), Some(&req), key)
            .await
        {
            Ok(body) => {
                finish_erase_slot(&mut write, &space.session.store, 0).await?;
                return Ok(Outcome::completion_with_body(body, completion).with_human_notice());
            }
            Err(Failure::Server { ref body, .. })
                if body["code"] == REQUEST_PREVIEW_CHANGED
                    && body["preview"].is_array()
                    && body["confirmation"].is_string() =>
            {
                if !matches!(view.mode, OutputMode::Json) {
                    output::hint("This changed since you read it.")?;
                }
                preview = body["preview"].clone();
                token = body["confirmation"].as_str().unwrap_or_default().to_owned();
            }
            Err(error) => {
                finish_erase_slot(&mut write, &space.session.store, error.exit_code()).await?;
                return Err(error);
            }
        }
    }
}

async fn finish_erase_slot(slot: &mut Option<WriteKey>, store: &Store, exit: u8) -> Result<()> {
    if let Some(key) = slot.take() {
        key.finish(store, exit).await?;
    }
    Ok(())
}

async fn read_or_finish_erase_key(
    prompt: &str,
    slot: &mut Option<WriteKey>,
    store: &Store,
    (preview, token, mode): (&Value, &str, OutputMode),
) -> Result<String> {
    match read_interactive_name(prompt) {
        Ok(typed) => Ok(typed),
        Err(error) => {
            finish_erase_slot(slot, store, error.exit_code()).await?;
            Err(if matches!(mode, OutputMode::Json) {
                error.local_with_confirmation(preview.clone(), token.to_owned())
            } else {
                error
            })
        }
    }
}

fn confirm_mismatch_error(target: &str) -> Failure {
    Failure::local(
        KNOWLEDGE_CONFIRM_MISMATCH,
        format!("The name doesn't match the {target}'s name exactly."),
    )
}

async fn resolve_agent_erase_name(
    space: &Space,
    entry: Option<&str>,
    name: Option<String>,
) -> Result<String> {
    match name {
        Some(name) => Ok(name),
        None => super::knowledge::read(
            space,
            entry.ok_or_else(|| {
                Failure::local(
                    CLI_USAGE,
                    "Give --name with --proposal when asking for an Approval.",
                )
            })?,
            None,
        )
        .await?
        .body["name"]
            .as_str()
            .ok_or_else(invalid_response)
            .map(str::to_owned),
    }
}

async fn ensure_erase_key<'a>(
    slot: &'a mut Option<WriteKey>,
    session: &Session,
    (id, path, confirmation, label): (Uuid, &str, &str, &str),
) -> Result<&'a WriteKey> {
    if let Some(key) = slot.take() {
        key.finish(&session.store, 1).await?;
    }
    let key = WriteKey::begin_with_target(&session.store, &session.sign_in).await?;
    bind_erase_target(&key, session, (id, path, confirmation, label)).await?;
    *slot = Some(key);
    slot.as_ref().ok_or_else(invalid_response)
}

async fn bind_erase_target(
    write: &WriteKey,
    session: &Session,
    (id, path, confirmation, label): (Uuid, &str, &str, &str),
) -> Result<()> {
    let observed = WriteTarget::builder()
        .id(id)
        .path(Some(path.to_owned()))
        .confirmation(Some(confirmation.to_owned()))
        .label(Some(label.to_owned()))
        .build();
    let bound = write.bind_target(&session.store, observed).await?;
    if bound.id != id || bound.path.as_deref() != Some(path) {
        return Err(bound_elsewhere());
    }
    Ok(())
}

// Another person can reuse the path while the prompt is open, so preview and erase name IDs.
async fn pinned(space: &Space, entry: &str) -> Result<(Space, String)> {
    let current = super::knowledge::read(space, entry, None).await?.body;
    let space_id = required_text(&current["space"], "id")?;
    let http = Http::for_session(&space.session)?;
    let space = super::knowledge_health::space_by_ids(&http, space, space_id).await?;
    Ok((space, required_text(&current, "id")?.to_owned()))
}

async fn read_preview(http: &Http, session: &Session, path: &str) -> Result<(Value, String)> {
    match http
        .authorized_without_key(
            session,
            Method::DELETE,
            path,
            Some(&json!({"confirm": false})),
        )
        .await
    {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            let confirmation = body["confirmation"]
                .as_str()
                .ok_or_else(invalid_response)?
                .to_owned();
            Ok((body["preview"].clone(), confirmation))
        }
        Err(error) => Err(error),
        Ok(_) => Err(invalid_response()),
    }
}

fn read_interactive_name(prompt: &str) -> Result<String> {
    if !io::stdin().is_terminal() {
        return Err(needs_confirmation());
    }
    let mut stderr = io::stderr().lock();
    write!(stderr, "{prompt}")?;
    stderr.flush()?;
    drop(stderr);
    let mut name = String::new();
    if io::stdin().read_line(&mut name)? == 0 {
        return Err(needs_confirmation());
    }
    Ok(name.trim_end_matches(['\n', '\r']).to_owned())
}

fn needs_confirmation() -> Failure {
    Failure::local(
        CLI_CANCELLED,
        "This needs confirming. Run it again with --name <name> --yes.",
    )
}

async fn erase_path(
    store: &Store,
    supplied: Option<&str>,
    (entry, proposal, version): (Option<String>, Option<String>, Option<i64>),
) -> Result<(Space, String, Option<String>)> {
    let (space, path, _, entry) =
        erase_path_inner(store, supplied, (entry, proposal, version), false).await?;
    Ok((space, path, entry))
}

fn entry_erase_target(
    space: &Space,
    entry: &str,
    version: Option<i64>,
) -> Result<(Space, String, Uuid, Option<String>)> {
    let uuid = Uuid::parse_str(entry).unwrap_or_else(|_| Uuid::nil());
    let suffix = version.map_or_else(|| "history".to_owned(), |n| format!("versions/{n}"));
    let path = space.knowledge_path(entry, Some(&suffix))?;
    Ok((space.clone(), path, uuid, Some(entry.to_owned())))
}

async fn erase_path_inner(
    store: &Store,
    supplied: Option<&str>,
    (entry, proposal, version): (Option<String>, Option<String>, Option<i64>),
    pin: bool,
) -> Result<(Space, String, Uuid, Option<String>)> {
    if let Some(proposal) = proposal {
        if version.is_some() {
            return Err(Failure::local(
                CLI_USAGE,
                "Cannot combine --version with --proposal.",
            ));
        }
        let (space, id, _) = super::knowledge_proposals::named(store, supplied, &proposal).await?;
        let uuid = Uuid::parse_str(&id).map_err(|_| invalid_response())?;
        let path = space.path(&[KNOWLEDGE_GROUP, "proposals", &id, "text"])?;
        return Ok((space, path, uuid, None));
    }
    let entry =
        entry.ok_or_else(|| Failure::local(CLI_USAGE, "Name an entry or give --proposal."))?;
    let (space, entry, _) =
        super::knowledge::entry_named(store, supplied, &entry, KNOWLEDGE_GROUP).await?;
    let (space, entry) = if pin {
        pinned(&space, &entry).await?
    } else {
        (space, entry)
    };
    entry_erase_target(&space, &entry, version)
}
