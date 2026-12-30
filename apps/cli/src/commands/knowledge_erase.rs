use std::io::{self, IsTerminal, Write};

use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::Space;
use crate::args::OutputMode;
use crate::constants::{
    CLI_CANCELLED, CLI_USAGE, KNOWLEDGE_CONFIRM_MISMATCH, KNOWLEDGE_GROUP, VALIDATION_FAILED,
};
use crate::credentials::{Session, Store};
use crate::error::{Failure, Result};
use crate::http::{Http, invalid_response, required_text};
use crate::output::Outcome;

pub(super) async fn erase(
    store: &Store,
    (supplied, entry, proposal): (Option<String>, Option<String>, Option<String>),
    (version, name): (Option<i64>, Option<String>),
    (yes, mode): (bool, OutputMode),
) -> Result<Outcome> {
    let http = Http::new()?;
    let (space, path, entry) = erase_path(
        &http,
        store,
        supplied.as_deref(),
        (entry, proposal, version),
    )
    .await?;
    let is_proposal = entry.is_none();
    let (target, completion) = if is_proposal {
        ("proposal's target", "Proposal text erased.")
    } else {
        ("entry", "Knowledge erased.")
    };
    let name = resolve_erase_name(
        &http,
        store,
        (&space, &path, entry.as_deref()),
        name,
        (yes, mode),
    )
    .await?;
    if name.is_empty() {
        return Err(Failure::local(
            KNOWLEDGE_CONFIRM_MISMATCH,
            format!("The name doesn't match the {target}'s name exactly."),
        ));
    }
    let body = http
        .authorized(
            &space.session,
            Method::DELETE,
            &path,
            Some(&json!({"confirm":true,"name":name})),
        )
        .await?;
    Ok(Outcome::completion_with_body(body, completion).with_human_notice())
}

async fn resolve_erase_name(
    http: &Http,
    store: &Store,
    (space, path, entry): (&Space, &str, Option<&str>),
    name: Option<String>,
    (yes, mode): (bool, OutputMode),
) -> Result<String> {
    if store.agent.is_some() {
        return match name {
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
        };
    }
    let preview = read_preview(http, &space.session, path).await?;
    super::space_members::print_preview(&preview, mode, yes && name.is_some())?;
    let prompt = if entry.is_none() {
        "Type the name of the entry this proposal targets to erase the proposal's text: "
    } else {
        "Type the entry's name to erase it: "
    };
    confirmation_name(name, yes, prompt).map_err(|error| {
        if matches!(mode, OutputMode::Json) {
            error.local_with_preview(preview)
        } else {
            error
        }
    })
}

// Another person can reuse the path while the prompt is open, so preview and erase name IDs.
async fn pinned(http: &Http, space: &Space, entry: &str) -> Result<(Space, String)> {
    let current = super::knowledge::read(space, entry, None).await?.body;
    let space_id = required_text(&current["space"], "id")?;
    let space = super::knowledge_health::space_by_ids(http, space, space_id).await?;
    Ok((space, required_text(&current, "id")?.to_owned()))
}

async fn read_preview(http: &Http, session: &Session, path: &str) -> Result<Value> {
    match http
        .authorized_without_key(
            session,
            Method::DELETE,
            path,
            Some(&json!({"confirm":false})),
        )
        .await
    {
        Err(Failure::Server { body, .. })
            if body["code"] == VALIDATION_FAILED && body["preview"].is_array() =>
        {
            Ok(body["preview"].clone())
        }
        Err(error) => Err(error),
        Ok(_) => Err(invalid_response()),
    }
}

fn confirmation_name(name: Option<String>, yes: bool, prompt: &str) -> Result<String> {
    if let Some(name) = name
        && yes
    {
        return Ok(name);
    }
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
    http: &Http,
    store: &Store,
    supplied: Option<&str>,
    (entry, proposal, version): (Option<String>, Option<String>, Option<i64>),
) -> Result<(Space, String, Option<String>)> {
    if let Some(proposal) = proposal {
        if version.is_some() {
            return Err(Failure::local(
                CLI_USAGE,
                "Cannot combine --version with --proposal.",
            ));
        }
        let (space, id, _) = super::knowledge_proposals::named(store, supplied, &proposal).await?;
        let path = space.path(&[KNOWLEDGE_GROUP, "proposals", &id, "text"])?;
        return Ok((space, path, None));
    }
    let entry =
        entry.ok_or_else(|| Failure::local(CLI_USAGE, "Name an entry or give --proposal."))?;
    let (space, entry, _) =
        super::knowledge::entry_named(store, supplied, &entry, KNOWLEDGE_GROUP).await?;
    let (space, entry) = if store.agent.is_some() {
        (space, entry)
    } else {
        pinned(http, &space, &entry).await?
    };
    let suffix = version.map_or_else(|| "history".to_owned(), |n| format!("versions/{n}"));
    let path = space.knowledge_path(&entry, Some(&suffix))?;
    Ok((space, path, Some(entry)))
}
