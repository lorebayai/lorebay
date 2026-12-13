use reqwest::Method;
use serde_json::{Value, json};

use crate::addressing::Space;
use crate::args::{ContentOptions, KnowledgeChanges, KnowledgeCommand, Page};
use crate::constants::KNOWLEDGE_GROUP;
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::Http;
use crate::output::{self, Field, Fields, Outcome};

use super::{Listing, content, display_field, list_page};

pub(super) async fn run(command: KnowledgeCommand, store: &Store) -> Result<Outcome> {
    match command {
        KnowledgeCommand::Change {
            space,
            entry,
            changes,
            version,
        } => change(store, space.as_deref(), &entry, changes, version).await,
        KnowledgeCommand::Create {
            space,
            path,
            name,
            summary,
            content: source,
        } => create(store, &space, (path, name), summary, source).await,
        KnowledgeCommand::Delete {
            space,
            entry,
            yes,
            version,
        } => delete_entry(store, space.as_deref(), &entry, version, yes).await,
        KnowledgeCommand::History { space, entry, page } => {
            let (space, entry) =
                Space::knowledge(store, space.as_deref(), &entry, KNOWLEDGE_GROUP)?;
            history(&space, &entry, page).await
        }
        KnowledgeCommand::List {
            space,
            prefix,
            keyword,
            page,
        } => {
            let space = Space::resolve(store, &space, KNOWLEDGE_GROUP)?;
            list(&space, page, [("prefix", prefix), ("keyword", keyword)]).await
        }
        KnowledgeCommand::Rollback {
            space,
            entry,
            version,
            source_version,
        } => rollback(store, space.as_deref(), &entry, source_version, version).await,
        KnowledgeCommand::Show {
            space,
            entry,
            version,
        } => show(store, space.as_deref(), &entry, version).await,
    }
}

pub(super) async fn read(space: &Space, entry: &str, version: Option<i64>) -> Result<Outcome> {
    let mut path = space.knowledge_path(entry, None)?;
    if let Some(version) = version {
        path.push_str(&format!("?r={version}"));
    }
    request(space, (Method::GET, path), None, None).await
}

async fn change(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    changes: KnowledgeChanges,
    version: i64,
) -> Result<Outcome> {
    if changes.path.is_some()
        && (changes.name.is_some()
            || changes.summary.is_some()
            || changes.content.content.is_some()
            || changes.content.content_file.is_some())
    {
        return Err(Failure::Usage(
            "--path cannot be combined with field edits. Use two separate commands: `lorebay knowledge change <entry> --path <path> ...` to move, then `lorebay knowledge change <entry> ...` with the field edits and the moved version.".to_owned(),
        ));
    }
    let (space, entry) = Space::knowledge(store, supplied, entry, KNOWLEDGE_GROUP)?;
    let (text, digest) = content::read(changes.content)?;
    if let Some(to) = changes.path {
        return request(
            &space,
            (Method::POST, space.knowledge_path(&entry, Some("move"))?),
            Some(&json!({"version":version,"to":to})),
            None,
        )
        .await;
    }
    let mut body = json!({"version":version});
    for (name, value) in [
        ("name", changes.name),
        ("summary", changes.summary),
        ("content", text),
    ] {
        if let Some(value) = value {
            body[name] = json!(value);
        }
    }
    request(
        &space,
        (Method::PATCH, space.knowledge_path(&entry, None)?),
        Some(&body),
        digest.as_deref(),
    )
    .await
}

async fn create(
    store: &Store,
    supplied: &str,
    (path, name): (String, Option<String>),
    summary: String,
    source: ContentOptions,
) -> Result<Outcome> {
    let space = Space::resolve(store, supplied, KNOWLEDGE_GROUP)?;
    let (text, digest) = content::read(source)?;
    request(
        &space,
        (Method::POST, space.path(&[KNOWLEDGE_GROUP])?),
        Some(&json!({"path":path,"name":name,"summary":summary,"content":text})),
        digest.as_deref(),
    )
    .await
}

async fn delete_entry(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    version: i64,
    yes: bool,
) -> Result<Outcome> {
    let (space, entry) = Space::knowledge(store, supplied, entry, KNOWLEDGE_GROUP)?;
    if !yes {
        output::confirm(
            "Delete",
            &format!("knowledge entry {entry} in {}", space.slug),
        )?;
    }
    request(
        &space,
        (
            Method::DELETE,
            format!("{}?version={version}", space.knowledge_path(&entry, None)?),
        ),
        None,
        None,
    )
    .await
}

async fn rollback(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    from: i64,
    version: i64,
) -> Result<Outcome> {
    let (space, entry) = Space::knowledge(store, supplied, entry, KNOWLEDGE_GROUP)?;
    request(
        &space,
        (Method::POST, space.knowledge_path(&entry, Some("restore"))?),
        Some(&json!({"from":from,"version":version})),
        None,
    )
    .await
}

async fn show(
    store: &Store,
    supplied: Option<&str>,
    entry: &str,
    version: Option<i64>,
) -> Result<Outcome> {
    let (space, entry) = Space::knowledge(store, supplied, entry, KNOWLEDGE_GROUP)?;
    read(&space, &entry, version).await
}

async fn history(space: &Space, entry: &str, page: Page) -> Result<Outcome> {
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.knowledge_path(entry, Some("history"))?)
            .command(format!(
                "knowledge history {} --space {}",
                output::shell_word(entry),
                space.argument()
            ))
            .columns(vec![
                "Version",
                "Kind",
                "Applied by",
                "Applied at",
                "Request",
            ])
            .fields(vec![
                "version",
                "kind",
                "applied_by",
                "applied_at",
                "request_key",
            ])
            .build(),
    )
    .await
}

async fn list(
    space: &Space,
    page: Page,
    filters: [(&'static str, Option<String>); 2],
) -> Result<Outcome> {
    let query: Vec<_> = filters
        .into_iter()
        .filter_map(|(name, value)| value.map(|value| (name, value)))
        .collect();
    let mut command = format!("knowledge list --space {}", space.argument());
    for (name, value) in &query {
        command.push_str(&format!(" --{name} {}", output::shell_word(value)));
    }
    list_page(
        &space.session,
        page,
        Listing::builder()
            .path(space.path(&[KNOWLEDGE_GROUP])?)
            .command(command)
            .query(query)
            .columns(vec!["Path", "Name", "Key", "Summary"])
            .fields(vec!["path", "name", "key", "summary"])
            .build(),
    )
    .await
}

async fn request(
    space: &Space,
    (method, path): (Method, String),
    body: Option<&Value>,
    digest: Option<&str>,
) -> Result<Outcome> {
    let body = Http::new()?
        .authorized_input(&space.session, (method, &path), body, digest)
        .await?;
    let values: Vec<_> = [
        ("Path", "path"),
        ("Name", "name"),
        ("Key", "key"),
        ("State", "state"),
        ("Version", "version"),
        ("Kind", "kind"),
        ("Summary", "summary"),
        ("Content", "content"),
        ("Applied by", "applied_by"),
        ("Applied at", "applied_at"),
    ]
    .into_iter()
    .map(|(label, field)| {
        let value = display_field(&body, field);
        if field == "content" {
            Field::Multiline(label, value)
        } else {
            Field::SingleLine(label, value)
        }
    })
    .collect();
    Ok(Outcome::new(body, Fields::builder().values(values).build()))
}
