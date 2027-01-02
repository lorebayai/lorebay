use reqwest::Method;
use serde_json::{Value, json};
use std::io::{IsTerminal, stdin};
use std::path::Path;
use typed_builder::TypedBuilder;
use url::form_urlencoded;

use crate::addressing::Space;
use crate::args::{
    CheckpointOptions, ContentOptions, OutlineOptions, OutputMode, Page, TaskChangeOptions,
    TaskClaimOptions, TaskCommand, TaskCreateOptions, TaskFilters, TaskFinishOptions,
    TaskShowOptions, TaskStartOptions, TaskSuggestOptions,
};
use crate::constants::{CLI_CONNECTION, CLI_USAGE, TASK_GROUP};
use crate::credentials::Store;
use crate::error::{Failure, Result};
use crate::http::{self, Http, required_text};
use crate::output::{self, Field, Fields, Outcome, Render, Table};

use super::agent_files::format_link_reports;
use super::knowledge_health::space_by_ids;
use super::not_me;
use super::pages::Paging;
use super::person_requests;
use super::records::{self, RecordKind};
use super::{
    Listing, content, display_field, display_time, display_value, list_page_with_total, next_page,
    page_outcome, read_page, shown_of_total,
};

pub(super) async fn run(command: TaskCommand, store: &Store, mode: OutputMode) -> Result<Outcome> {
    match command {
        TaskCommand::Address { .. }
        | TaskCommand::DeclineSuggestion { .. }
        | TaskCommand::Suggest(_)
        | TaskCommand::Withdraw { .. } => run_suggestion(command, store).await,
        TaskCommand::Accept { .. } | TaskCommand::Decline { .. } | TaskCommand::Return { .. } => {
            run_verdict(command, store).await
        }
        TaskCommand::AskSponsor { .. }
        | TaskCommand::Cancel { .. }
        | TaskCommand::RemoveBlocker { .. } => run_task_action(command, store).await,
        TaskCommand::Change(options) => run_change(store, options).await,
        TaskCommand::Checkpoint(options) => checkpoint(store, options).await,
        TaskCommand::Claim(options) => claim(store, options).await,
        TaskCommand::Create(options) => create(store, options).await,
        TaskCommand::Finish(options) => finish(store, options).await,
        TaskCommand::History { space, task, page } => run_history(store, space, task, page).await,
        TaskCommand::List {
            space,
            page,
            filters,
        } => run_list(store, space.as_deref(), page, filters, mode).await,
        TaskCommand::NotMe {
            space,
            task,
            decision,
            yes,
        } => not_me::task(store, (space.as_deref(), &task), decision, (yes, mode)).await,
        TaskCommand::Outline {
            space,
            task,
            options,
        } => outline(store, space.as_deref(), &task, options).await,
        TaskCommand::Review {
            space,
            task,
            reviewer,
        } => run_review(store, space, task, reviewer).await,
        TaskCommand::Show(options) => show(store, options, mode).await,
        TaskCommand::Start(options) => start(store, options).await,
        TaskCommand::Verify {
            space,
            task,
            item,
            pass,
            evidence,
            note,
            version,
            ..
        } => run_verify(space, task, (item, pass, evidence, note, version), store).await,
    }
}

async fn run_suggestion(command: TaskCommand, store: &Store) -> Result<Outcome> {
    match command {
        TaskCommand::Suggest(options) => suggest(store, options).await,
        TaskCommand::Withdraw { space, suggestion } => {
            withdraw_suggestion(store, space.as_deref(), &suggestion).await
        }
        TaskCommand::Address {
            space,
            suggestion,
            by,
        } => address_suggestion(store, space.as_deref(), &suggestion, &by).await,
        TaskCommand::DeclineSuggestion {
            space,
            suggestion,
            reason,
        } => decline_suggestion(store, space.as_deref(), &suggestion, &reason).await,
        _ => Err(Failure::local(CLI_USAGE, "expected suggestion subcommand")),
    }
}

async fn run_task_action(command: TaskCommand, store: &Store) -> Result<Outcome> {
    match command {
        TaskCommand::AskSponsor { space, task, words } => {
            ask_sponsor(store, space.as_deref(), &task, &words).await
        }
        TaskCommand::Cancel {
            space,
            task_id,
            reason,
            yes,
        } => run_cancel(store, space, task_id, reason, yes).await,
        TaskCommand::RemoveBlocker {
            space,
            task,
            blocker,
        } => run_remove_blocker(store, space, task, blocker).await,
        _ => Err(Failure::local(CLI_USAGE, "expected task action subcommand")),
    }
}

async fn run_list(
    store: &Store,
    space: Option<&str>,
    page: Page,
    filters: TaskFilters,
    mode: OutputMode,
) -> Result<Outcome> {
    let space = Space::required(store, space, TASK_GROUP).await?;
    list(&space, page, filters, mode).await
}

async fn ask_sponsor(
    store: &Store,
    space: Option<&str>,
    task: &str,
    words: &str,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space, task).await?;
    let path = space.path(&[TASKS, &task, "ask-sponsor"])?;
    let payload = json!({ "words": words });
    person_requests::request(&space.session, (Method::POST, path), Some(&payload), None).await
}

async fn run_cancel(
    store: &Store,
    space: Option<String>,
    task_id: String,
    reason: String,
    yes: bool,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space.as_deref(), &task_id).await?;
    cancel(&space, &task, &reason, yes).await
}

async fn run_remove_blocker(
    store: &Store,
    space: Option<String>,
    task: String,
    blocker: String,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space.as_deref(), &task).await?;
    let blocker = records::same_space_item(&space, &blocker, RecordKind::Task, "blocker").await?;
    remove_blocker(&space, &task, &blocker).await
}

async fn run_change(store: &Store, options: TaskChangeOptions) -> Result<Outcome> {
    let (space, task) = task_named(store, options.space.as_deref(), &options.task).await?;
    change(&space, &task, options).await
}

async fn run_history(
    store: &Store,
    space: Option<String>,
    task: String,
    page: Page,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space.as_deref(), &task).await?;
    history(&space, &task, page).await
}

async fn start(store: &Store, options: TaskStartOptions) -> Result<Outcome> {
    let space = Space::required(
        store,
        options.space.as_deref().or_else(|| store.agent_space()),
        TASK_GROUP,
    )
    .await?;
    let mut request = json!({"title": options.title});
    if let Some(goal) = options.goal {
        request["goal"] = json!(goal);
    }
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[TASKS])?,
            Some(&request),
        )
        .await?;
    Ok(created_task_output(body))
}

async fn create(store: &Store, options: TaskCreateOptions) -> Result<Outcome> {
    let (space, parent) = task_named(store, options.space.as_deref(), &options.parent).await?;
    let http = Http::for_session(&space.session)?;
    let parent = http
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[TASKS, &parent])?,
            None,
        )
        .await?;
    let mut request = json!({"title": options.title, "parent": required_text(&parent, "task_id")?});
    if let Some(brief) = options.brief {
        request["brief"] = json!(brief);
    }
    for (field, values) in [
        ("blocked_by", options.blocked_by),
        ("knowledge", options.knowledge),
    ] {
        if !values.is_empty() {
            request[field] = json!(values);
        }
    }
    let body = http
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[TASKS])?,
            Some(&request),
        )
        .await?;
    Ok(created_task_output(body))
}

async fn claim(store: &Store, options: TaskClaimOptions) -> Result<Outcome> {
    let (space, task) = task_named(store, options.space.as_deref(), &options.task).await?;
    let request = options.take_over.then(|| json!({"take_over": true}));
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[TASKS, &task, "claim"])?,
            request.as_ref(),
        )
        .await?;
    Ok(task_output(body, None))
}

fn created_task_output(body: Value) -> Outcome {
    let mut fields = vec![
        Field::SingleLine("Key", display_value(&body["key"])),
        Field::SingleLine("Title", display_value(&body["title"])),
    ];
    if !body["goal"].is_null() {
        push_standard_field(&body, &mut fields, "Goal", "goal");
    }
    push_short_link(&body, &mut fields);
    if !body["parent"].is_null() {
        push_standard_field(&body, &mut fields, "Parent", "parent");
    }
    if !body["claim"].is_null() {
        fields.push(Field::SingleLine(
            "Claim lapses at",
            display_time(&body["claim"]["lapses_at"]),
        ));
    }
    Outcome::new(body, Fields::builder().values(fields).build())
}

async fn run_review(
    store: &Store,
    space: Option<String>,
    task: String,
    reviewer: Option<String>,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space.as_deref(), &task).await?;
    review(&space, &task, reviewer.as_deref()).await
}

async fn show(store: &Store, options: TaskShowOptions, mode: OutputMode) -> Result<Outcome> {
    let (space, task) = task_named(store, options.space.as_deref(), &options.task).await?;
    if options.results {
        result_versions(&space, &task, Page::builder().after(options.after).build()).await
    } else if matches!(mode, OutputMode::Human) && store.agent.is_none() {
        read_with_take_back(&space, &task).await
    } else {
        read(&space, &task).await
    }
}

async fn checkpoint(store: &Store, options: CheckpointOptions) -> Result<Outcome> {
    let (space, task) = task_named(store, options.space.as_deref(), &options.task).await?;
    let text = ContentOptions::builder()
        .content(options.body)
        .content_file(options.body_file)
        .build();
    let (text, digest) = content::read(text)?;
    let mut request = json!({"headline": options.headline});
    if let Some(spend) = super::spend::report(options.spend) {
        request["spend"] = spend;
    }
    if let Some(text) = text {
        request["body"] = json!(text);
    }
    if let Some((done, of)) = options.steps {
        request["steps"] = json!({"done": done, "of": of});
    }
    let path = space.path(&["tasks", &task, "checkpoints"])?;
    let target = (Method::POST, path.as_str());
    let body = super::spend::send(&space.session, target, request, digest.as_deref()).await?;
    Ok(checkpoint_output(body))
}

fn checkpoint_output(body: Value) -> Outcome {
    let saved = &body["checkpoint"];
    let task = format!(
        "{} {}",
        display_value(&body["key"]),
        display_value(&body["title"])
    );
    let mut fields = vec![Field::SingleLine("Task", task)];
    push_short_link(&body, &mut fields);
    fields.push(Field::SingleLine(
        "Checkpoint",
        display_value(&saved["headline"]),
    ));
    if let Some(steps) = saved["steps"].as_object() {
        let steps = format!("{} of {}", steps["done"], steps["of"]);
        fields.push(Field::SingleLine("Steps", steps));
    }
    if let Some(text) = saved["body"].as_str() {
        let text = multiline_indent(text.trim_end_matches('\n'));
        fields.push(Field::Multiline("Body", text));
    }
    fields.push(Field::SingleLine("Saved at", display_time(&saved["at"])));
    fields.push(Field::SingleLine("ID", display_value(&saved["id"])));
    if let Some(next) = body["next"].as_str() {
        fields.push(Field::SingleLine("Next", next.to_owned()));
    }
    Outcome::new(body, Fields::builder().values(fields).build())
}

pub(super) async fn suggestion_named(
    store: &Store,
    space: Option<&str>,
    suggestion: &str,
) -> Result<(Space, String)> {
    let named = records::named(store, space, suggestion, RecordKind::Suggestion).await?;
    Space::item(
        &named.store,
        named.space.as_deref(),
        &named.item,
        TASK_GROUP,
    )
    .await
}

pub(super) async fn task_named(
    store: &Store,
    space: Option<&str>,
    task: &str,
) -> Result<(Space, String)> {
    let named = records::named(store, space, task, RecordKind::Task).await?;
    let store = &named.store;
    Space::task(store, named.space.as_deref(), &named.item).await
}

async fn run_verify(
    space: Option<String>,
    task: String,
    (item, pass, evidence, note, version): (
        String,
        bool,
        Option<String>,
        Option<String>,
        Option<i64>,
    ),
    store: &Store,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space.as_deref(), &task).await?;
    verify(
        &space,
        &task,
        VerifyOptions {
            item,
            pass,
            evidence,
            note,
            version,
        },
    )
    .await
}

struct VerifyOptions {
    item: String,
    pass: bool,
    evidence: Option<String>,
    note: Option<String>,
    version: Option<i64>,
}

async fn verify(space: &Space, task: &str, options: VerifyOptions) -> Result<Outcome> {
    let mut payload = json!({"pass": options.pass});
    if let Some(evidence) = options.evidence {
        payload["evidence"] = json!(evidence);
    }
    if let Some(note) = options.note {
        payload["note"] = json!(note);
    }
    if let Some(version) = options.version {
        payload["version"] = json!(version);
    }
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[TASKS, task, "verified", &options.item, "verify"])?,
            Some(&payload),
        )
        .await?;
    Ok(verify_output(body))
}

fn verify_output(body: Value) -> Outcome {
    let item = &body["item"];
    let mut fields = vec![Field::SingleLine("Task", display_field(&body, "key"))];
    push_short_link(&body, &mut fields);
    fields.extend([
        Field::SingleLine("Version", display_field(&body, "version")),
        Field::SingleLine("Item", display_field(item, "key")),
        Field::SingleLine("State", display_field(item, "state_line")),
        Field::Multiline("What", display_field(item, "what").replace('\n', "\n  ")),
    ]);
    if let Some(latest) = item["outcomes"].as_array().and_then(|list| list.last()) {
        if let Some(evidence) = latest["evidence"].as_str() {
            fields.push(Field::SingleLine("Evidence", evidence.to_owned()));
        }
        if let Some(note) = latest["note"].as_str() {
            fields.push(Field::Multiline("Note", note.replace('\n', "\n  ")));
        }
    }
    fields.push(Field::SingleLine(
        "Verified",
        display_field(&body, "verified_count"),
    ));
    Outcome::new(body, Fields::builder().values(fields).build())
}

async fn review(space: &Space, task: &str, reviewer: Option<&str>) -> Result<Outcome> {
    let payload = match reviewer {
        Some(reviewer) => json!({ "reviewer": reviewer }),
        None => json!({}),
    };
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[TASKS, task, "review"])?,
            Some(&payload),
        )
        .await?;
    Ok(review_output(body))
}

fn review_output(body: Value) -> Outcome {
    let mut fields = vec![Field::SingleLine("Task", display_field(&body, "key"))];
    push_short_link(&body, &mut fields);
    fields.extend([
        Field::SingleLine("Version", display_field(&body, "version")),
        Field::SingleLine("Review", display_field(&body, "review_words")),
    ]);
    if let Some(reason) = body["review_reason"].as_str() {
        fields.push(Field::SingleLine("Reason", reason.to_owned()));
    }
    if body["request"].is_object() {
        fields.push(Field::SingleLine(
            "Request",
            format_waiting_request(&body["request"]),
        ));
    }
    Outcome::new(body, Fields::builder().values(fields).build())
}

async fn post_verdict(space: &Space, task: &str, verb: &str, payload: Value) -> Result<Outcome> {
    let body = Http::for_session(&space.session)?
        .decision(
            &space.session,
            &space.path(&[TASKS, task, verb])?,
            &payload,
            None,
        )
        .await?;
    Ok(Outcome::recovered_decision(&body).unwrap_or_else(|| verdict_output(body)))
}

fn verdict_output(body: Value) -> Outcome {
    let verdict = &body["verdict"];
    let mut fields = vec![Field::SingleLine("Task", display_field(&body, "key"))];
    push_short_link(&body, &mut fields);
    fields.extend([
        Field::SingleLine("Verdict", display_field(verdict, "words")),
        Field::SingleLine("Review", display_field(&body, "review_words")),
        Field::SingleLine("Review revision", display_field(&body, "review_revision")),
        Field::SingleLine("Channel", display_field(verdict, "channel")),
    ]);
    if let Some(reason) = verdict["reason"].as_str() {
        fields.push(Field::SingleLine("Reason", reason.to_owned()));
    }
    Outcome::new(body, Fields::builder().values(fields).build())
}

async fn run_verdict(command: TaskCommand, store: &Store) -> Result<Outcome> {
    let (space, task, verb, mut payload) = match command {
        TaskCommand::Accept {
            space,
            task,
            version,
            after,
        } => (
            space,
            task,
            "accept",
            json!({"version": version, "review_revision": after}),
        ),
        TaskCommand::Return {
            space,
            task,
            version,
            reason,
            tag,
            after,
        } => {
            let mut payload = json!({
                "version": version,
                "reason": reason,
                "review_revision": after,
            });
            if let Some(tag) = tag {
                payload["tag"] = json!(tag.as_str());
            }
            (space, task, "return", payload)
        }
        TaskCommand::Decline {
            space,
            task,
            version,
            reason,
            of,
            after,
        } => {
            let mut payload = json!({
                "version": version,
                "reason": reason.as_str(),
                "review_revision": after,
            });
            if let Some(of) = of {
                payload["of"] = json!(of);
            }
            (space, task, "decline", payload)
        }
        _ => return Err(Failure::local(CLI_USAGE, "Unknown task verdict command.")),
    };
    let (space, task) = task_named(store, space.as_deref(), &task).await?;
    if let Some(of) = payload["of"].as_str().map(str::to_owned) {
        let resolved = records::same_space_item(&space, &of, RecordKind::Task, "--of").await?;
        payload["of"] = json!(resolved);
    }
    post_verdict(&space, &task, verb, payload).await
}

pub(super) async fn read(space: &Space, task: &str) -> Result<Outcome> {
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &space.path(&[TASKS, task])?,
            None,
        )
        .await?;
    Ok(task_output(body, None))
}

async fn read_with_take_back(space: &Space, task: &str) -> Result<Outcome> {
    let listing = results_listing(space, task, String::new())?;
    let body = read_page(
        &space.session,
        &Page::builder().after(None).build(),
        &listing,
    )
    .await?;
    let mut lines = Vec::new();
    push_take_back_lines(&body["results"]["items"], &mut lines);
    let mut next = results_cursor(&body);
    if next.is_some() {
        let task_id = required_text(&body, "task_id")?;
        let space_id = required_text(&body["space"], "id")?;
        let by_id = space_by_ids(&Http::for_session(&space.session)?, space, space_id).await?;
        let listing = results_listing(&by_id, task_id, String::new())?;
        while let Some(cursor) = next {
            let page = read_page(
                &by_id.session,
                &Page::builder().after(cursor).build(),
                &listing,
            )
            .await?;
            push_take_back_lines(&page["results"]["items"], &mut lines);
            next = results_cursor(&page);
        }
    }
    Ok(task_output(body, take_back_field(lines)))
}

fn results_listing(space: &Space, task: &str, command: String) -> Result<Listing> {
    Ok(Listing::builder()
        .path(space.path(&[TASKS, task])?)
        .command(command)
        .query(vec![(INCLUDE_RESULTS, "true".to_owned())])
        .columns(Vec::new())
        .fields(Vec::new())
        .build())
}

fn results_cursor(body: &Value) -> Option<String> {
    body["results"]["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_owned)
}

fn push_take_back_lines(versions: &Value, lines: &mut Vec<String>) {
    for version in versions.as_array().into_iter().flatten() {
        push_version_take_back_lines(version, lines);
    }
}

fn push_version_take_back_lines(version: &Value, lines: &mut Vec<String>) {
    for verdict in version["verdicts"].as_array().into_iter().flatten() {
        let not_me = &verdict["not_me"];
        if not_me["state"] == "available" && not_me["operation"] == NOT_ME_TASK {
            let Some(decision) = not_me["decision"].as_str() else {
                continue;
            };
            lines.push(format!(
                "{decision} · v{} · {}",
                display_field(verdict, "version"),
                display_field(verdict, "words")
            ));
        }
    }
}

fn take_back_field(lines: Vec<String>) -> Option<Field> {
    (!lines.is_empty()).then(|| {
        Field::Multiline(
            "Verdicts you can take back",
            format!("\n  {}", lines.join("\n  ")),
        )
    })
}

const HISTORY: &str = "history";
const INCLUDE_RESULTS: &str = "include_results";
const NOT_ME_TASK: &str = "not_me_task";
const OWN: &str = "own";
const TASKS: &str = "tasks";

async fn change(space: &Space, task_id: &str, options: TaskChangeOptions) -> Result<Outcome> {
    let (mut request, digest) = match options.body_file {
        Some(path) => content::read_json_object(&path, "Give the change body as a JSON object.")?,
        None => (serde_json::Map::new(), None),
    };
    for (field, value) in [("title", options.title), ("goal", options.goal)] {
        if let Some(value) = value {
            request.insert(field.into(), json!(value));
        }
    }
    let body = Http::for_session(&space.session)?
        .authorized_input(
            &space.session,
            (Method::PATCH, &space.path(&[TASKS, task_id])?),
            Some(&Value::Object(request)),
            digest.as_deref(),
        )
        .await?;
    Ok(task_output(body, None))
}

async fn cancel(space: &Space, task_id: &str, reason: &str, yes: bool) -> Result<Outcome> {
    let http = Http::for_session(&space.session)?;
    let (space, id) = super::pin_target(
        &http,
        space,
        Some((&space.path(&[TASKS, task_id])?, "task_id")),
    )
    .await?;
    let id = id.ok_or_else(http::invalid_response)?;
    let path = space.path(&[TASKS, &id, "cancel"])?;
    if !yes {
        let preview = match http
            .authorized(
                &space.session,
                Method::POST,
                &path,
                Some(&json!({"reason":reason,"confirm":false})),
            )
            .await
        {
            Err(error)
                if error.body()["code"] == "validation.failed"
                    && error.body()["preview"]
                        .as_array()
                        .is_some_and(|items| items.first().is_some_and(Value::is_string)) =>
            {
                error.body()
            }
            Err(error) => return Err(error),
            Ok(_) => {
                return Err(Failure::local(
                    CLI_CONNECTION,
                    "The server did not return a confirmation preview.",
                ));
            }
        };
        if stdin().is_terminal() {
            output::hint(preview["preview"][0].as_str().unwrap_or_default())?;
        }
        output::confirm("Cancel task", task_id)?;
    }
    let body = http
        .authorized(
            &space.session,
            Method::POST,
            &path,
            Some(&json!({"reason":reason,"confirm":true})),
        )
        .await?;
    Ok(task_output(body, None))
}

async fn remove_blocker(space: &Space, task_id: &str, blocker_id: &str) -> Result<Outcome> {
    let http = Http::for_session(&space.session)?;
    let (space, id) = super::pin_target(
        &http,
        space,
        Some((&space.path(&[TASKS, task_id])?, "task_id")),
    )
    .await?;
    let id = id.ok_or_else(http::invalid_response)?;
    let path = space.path(&[TASKS, &id, "blockers", blocker_id])?;
    let body = http
        .authorized(&space.session, Method::DELETE, &path, None)
        .await?;
    Ok(task_output(body, None))
}

async fn list(
    space: &Space,
    page: Page,
    filters: TaskFilters,
    mode: OutputMode,
) -> Result<Outcome> {
    let query = filter_query(filters);
    let mut command = format!("task list --space {}", space.argument());
    for (name, value) in &query {
        if matches!(*name, OWN | "claimable") {
            command.push_str(&format!(" --{name}"));
        } else {
            command.push_str(&format!(" --{name} {}", output::shell_word(value)));
        }
    }
    list_page_with_total(
        &space.session,
        page,
        mode,
        Listing::builder()
            .path(space.path(&[TASKS])?)
            .command(command)
            .query(query)
            .paging(Paging::Grouped)
            .columns(vec![
                "Group",
                "Key",
                "Title",
                "Goal",
                "State",
                "Person",
                "Agent name",
                "Holder",
                "Claim",
                "Flags",
                "Reason",
                "Parent",
                "Planner",
                "Planner agent",
                "Last activity at",
                "Short link",
            ])
            .fields(vec![
                "group",
                "key",
                "title",
                "goal",
                "state",
                "person",
                "agent_name",
                "holder",
                "claim",
                "flags",
                "state_reason",
                "parent",
                "planner",
                "planner_agent_name",
                "last_activity_at",
                "short_link",
            ])
            .display_field(task_field as fn(&Value, &str) -> String)
            .build(),
    )
    .await
}

fn task_field(item: &Value, field: &str) -> String {
    if field == "flags" {
        item["flags"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|flag| flag["words"].as_str())
            .collect::<Vec<_>>()
            .join(" · ")
    } else if field == "claim" {
        let claim = &item["claim"];
        if claim.is_null() {
            String::new()
        } else {
            display_time(&claim["lapses_at"])
        }
    } else if field == "state"
        && item["state"] == "canceled"
        && item["state_changed_agent_id"].is_null()
    {
        item["state_changed_by"].as_str().map_or_else(
            || "canceled".into(),
            |person| format!("canceled by {person}"),
        )
    } else if field == "goal" {
        if item["goal"].is_null() {
            "Unfiled".into()
        } else {
            display_value(&item["goal"]["key"])
        }
    } else if field == "parent" {
        display_value(&item["parent"]["key"])
    } else if field == "state_reason" {
        item["waiting_request"]["say"]
            .as_str()
            .or_else(|| item["review_request"]["say"].as_str())
            .or_else(|| item["review_reason"].as_str())
            .map(str::to_owned)
            .unwrap_or_else(|| display_field(item, field))
    } else if field.ends_with("_at") {
        display_time(&item[field])
    } else {
        display_field(item, field)
    }
}

async fn history(space: &Space, task: &str, page: Page) -> Result<Outcome> {
    let listing = checkpoints(space, task)?;
    let body = read_page(&space.session, &page, &listing).await?;
    let mut outcome = page_outcome(&listing, &body)?;
    let count = body["count"].as_u64().ok_or_else(http::invalid_response)?;
    if let Value::Array(items) = &mut outcome.body {
        items.push(json!({"count": count}));
    }
    Ok(outcome.with_human_footer(format!("Checkpoints: {count}")))
}

async fn result_versions(space: &Space, task: &str, page: Page) -> Result<Outcome> {
    let command = format!(
        "task show {} --space {} --results",
        output::shell_word(task),
        space.argument()
    );
    let listing = results_listing(space, task, command)?;
    let body = read_page(&space.session, &page, &listing).await?;
    let items = body["results"]["items"]
        .as_array()
        .ok_or_else(http::invalid_response)?;
    let total = body["result_version"]
        .as_u64()
        .ok_or_else(http::invalid_response)?;
    let mut outcome = Outcome::list(
        items.clone(),
        ResultVersions::builder()
            .versions(items.iter().map(version_fields).collect::<Vec<_>>())
            .build(),
    );
    outcome.delivery = output::extract_delivery(&body);
    outcome.notice = output::extract_notice(&body);
    if let Some(cursor) = body["results"]["next_cursor"]
        .as_str()
        .filter(|cursor| !cursor.is_empty())
    {
        outcome.next = Some(next_page(&listing.command, cursor));
        outcome = outcome.with_human_footer(shown_of_total(None, items.len(), total));
    }
    Ok(outcome)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ResultVersions {
    versions: Vec<(String, Fields)>,
}

impl Render for ResultVersions {
    fn human(&self) -> String {
        self.versions
            .iter()
            .map(|(head, fields)| format!("{}\n{}", output::safe(head), fields.human()))
            .collect::<Vec<_>>()
            .join("\n\n")
    }
}

fn version_fields(version: &Value) -> (String, Fields) {
    let head = format!(
        "v{} · {} · {} · {}",
        display_field(version, "version"),
        display_field(version, "review_words"),
        display_field(version, "agent_name"),
        display_time(&version["created_at"])
    );
    let mut fields = Vec::new();
    push_result_sections(
        &version["result"],
        version["agent_name"].as_str(),
        &mut fields,
    );
    if let Some(verdicts) = verdict_lines(&version["verdicts"]) {
        fields.push(verdicts);
    }
    let mut take_back = Vec::new();
    push_version_take_back_lines(version, &mut take_back);
    if let Some(take_back) = take_back_field(take_back) {
        fields.push(take_back);
    }
    (head, Fields::builder().values(fields).build())
}

async fn outline(
    store: &Store,
    space: Option<&str>,
    task: &str,
    options: OutlineOptions,
) -> Result<Outcome> {
    let (space, task) = task_named(store, space, task).await?;
    let mut query = form_urlencoded::Serializer::new(String::new());
    query.append_pair("text", "true");
    for (name, value) in [
        ("chapter", options.chapter.map(|number| number.to_string())),
        ("part", options.part.map(|number| number.to_string())),
        ("revision", options.revision),
        (
            "order",
            options.order.map(|order| order.as_str().to_owned()),
        ),
    ] {
        if let Some(value) = value {
            query.append_pair(name, &value);
        }
    }
    let path = space.path(&[TASKS, &task, "outline"])?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::GET,
            &format!("{path}?{}", query.finish()),
            None,
        )
        .await?;
    let text = body["text"]
        .as_str()
        .ok_or_else(http::invalid_response)?
        .to_owned();
    let link = body["short_link"].as_str().map(str::to_owned);
    let outcome = Outcome::text(body, text);
    Ok(match link {
        Some(link) => outcome.with_human_header(format!("Short link: {link}")),
        None => outcome,
    })
}

fn checkpoints(space: &Space, task: &str) -> Result<Listing> {
    Ok(Listing::builder()
        .path(space.path(&[TASKS, task, HISTORY])?)
        .command(format!(
            "task {HISTORY} {} --space {}",
            output::shell_word(task),
            space.argument()
        ))
        .columns(vec![
            "Chapter",
            "At",
            "Agent name",
            "Headline",
            "Steps",
            "Body",
        ])
        .fields(vec!["chapter", "at", "agent", "headline", "steps", "body"])
        .multiline_columns(vec![5])
        .display_field(checkpoint_field as fn(&Value, &str) -> String)
        .build())
}

fn checkpoint_field(item: &Value, field: &str) -> String {
    match field {
        "agent" => display_value(&item["agent"]["name"]),
        "steps" if item["steps"].is_null() => String::new(),
        "steps" => format!("{} of {}", item["steps"]["done"], item["steps"]["of"]),
        "at" => display_time(&item["at"]),
        _ => display_field(item, field),
    }
}

fn filter_query(filters: TaskFilters) -> Vec<(&'static str, String)> {
    let mut query = Vec::new();
    for (name, value) in [
        ("person", filters.person),
        ("agent", filters.agent),
        ("goal", filters.goal),
        (
            "state",
            filters.state.map(|state| state.as_str().to_owned()),
        ),
        ("keyword", filters.keyword),
    ] {
        if let Some(value) = value {
            query.push((name, value));
        }
    }
    if filters.claimable {
        query.push(("claimable", "true".to_owned()));
    }
    if filters.own {
        query.push((OWN, "true".to_owned()));
    }
    query
}

fn task_output(body: Value, take_back: Option<Field>) -> Outcome {
    let mut fields = Vec::new();
    for (label, field) in [
        ("Key", "key"),
        ("Short link", "short_link"),
        ("Task ID", "task_id"),
        ("Goal", "goal"),
        ("Parent", "parent"),
        ("Title", "title"),
        ("State", "state"),
        ("Waiting on", "waiting_requests"),
        ("Person", "person"),
        ("Agent name", "agent_name"),
        ("Holder", "holder"),
        ("Claim", "claim"),
        ("Flags", "flags"),
    ] {
        push_standard_field(&body, &mut fields, label, field);
    }
    if let Some(say) = body["offer"]["say"].as_str() {
        fields.push(Field::SingleLine("Offer", say.to_owned()));
    }
    push_plan_fields(&body, &mut fields);
    push_reason_fields(&body, &mut fields);
    for (label, field) in [
        ("State changed by", "state_changed_by"),
        ("State changed agent", "state_changed_agent_name"),
        ("State changed at", "state_changed_at"),
        ("Planner", "planner"),
        ("Planner agent", "planner_agent_name"),
        ("Created at", "created_at"),
        ("Started at", "started_at"),
        ("Ended at", "ended_at"),
        ("Last activity at", "last_activity_at"),
    ] {
        push_standard_field(&body, &mut fields, label, field);
    }
    push_result_fields(&body, &mut fields);
    push_stepped_in(&body, &mut fields);
    let suggestions = body["suggestions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(suggestion_line)
        .collect::<Vec<_>>();
    if !suggestions.is_empty() {
        fields.push(Field::Multiline("Suggestions", suggestions.join("\n")));
    }
    if let Some(take_back) = take_back {
        fields.push(take_back);
    }
    if body["attempt"].as_i64().is_some_and(|attempt| attempt >= 2) {
        fields.push(Field::SingleLine("Attempt", task_field(&body, "attempt")));
    }
    fields.push(Field::Multiline("Files", task_files(&body["files"])));
    Outcome::new(body, Fields::builder().values(fields).build())
}

fn push_stepped_in(body: &Value, fields: &mut Vec<Field>) {
    let stepped_in = &body["stepped_in"];
    if stepped_in.is_null() {
        return;
    }
    let lines = stepped_in["suggestions"]
        .as_array()
        .into_iter()
        .flatten()
        .map(suggestion_line)
        .chain(
            stepped_in["answers"]
                .as_array()
                .into_iter()
                .flatten()
                .map(stepped_in_answer_line),
        )
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return;
    }
    fields.push(Field::Multiline(
        "Where people stepped in",
        lines.join("\n"),
    ));
}

fn stepped_in_answer_line(answer: &Value) -> String {
    if let Some(say) = answer["say"].as_str() {
        return say.to_owned();
    }
    let outcome = answer["resolution"]["outcome"]
        .as_str()
        .map_or_else(String::new, |words| format!(": {words}"));
    format!(
        "{} {} by {}{outcome} · {}",
        display_value(&answer["key"]),
        display_value(&answer["status"]),
        display_value(&answer["decided_by"]),
        display_time(&answer["decided_at"])
    )
}

fn push_short_link(body: &Value, fields: &mut Vec<Field>) {
    if let Some(link) = body["short_link"].as_str() {
        fields.push(Field::SingleLine("Short link", link.to_owned()));
    }
}

fn push_standard_field(body: &Value, fields: &mut Vec<Field>, label: &'static str, field: &str) {
    if field == "short_link" {
        push_short_link(body, fields);
        return;
    }
    if field == "waiting_requests" {
        if body[field]
            .as_array()
            .is_some_and(|requests| !requests.is_empty())
        {
            fields.push(Field::SingleLine(
                label,
                task_waiting_requests(&body[field]),
            ));
        }
        return;
    }
    if field == "goal" {
        let value = if body["goal"].is_null() {
            "Unfiled".into()
        } else {
            format!(
                "{} · {}",
                display_value(&body["goal"]["key"]),
                display_value(&body["goal"]["title"])
            )
        };
        fields.push(Field::SingleLine(label, value));
        return;
    }
    let value = task_field(body, field);
    if field == "title" {
        fields.push(Field::Multiline(label, value.replace('\n', "\n  ")));
    } else {
        fields.push(Field::SingleLine(label, value));
    }
}

fn push_plan_fields(body: &Value, fields: &mut Vec<Field>) {
    if let Some(brief) = body["brief"].as_str() {
        fields.push(Field::SingleLine("Brief", brief.to_owned()));
    }
    for (label, field) in [("Blocked by", "blocked_by"), ("Blocks", "blocks")] {
        push_plan_lines(label, &body[field], fields, linked_task_line);
    }
    push_plan_lines(
        "Blockers removed",
        &body["blockers_removed"],
        fields,
        |entry| {
            format!(
                "{} · {} · {}",
                linked_task_line(&entry["task"]),
                display_value(&entry["by"]["name"]),
                display_time(&entry["at"]),
            )
        },
    );
    push_plan_lines("Sub-tasks", &body["subtasks"], fields, |task| {
        let line = linked_task_line(task);
        match task["agent_name"].as_str() {
            Some(agent) => format!("{line} · {agent}"),
            None => line,
        }
    });
    if let Some(more) = body["more_subtasks"].as_str() {
        fields.push(Field::SingleLine("More sub-tasks", more.to_owned()));
    }
    push_plan_lines("Knowledge", &body["knowledge"], fields, |entry| {
        let removed = if entry["removed"] == true {
            " · removed"
        } else {
            ""
        };
        format!("{}{removed}", display_value(&entry["path"]))
    });
}

fn linked_task_line(task: &Value) -> String {
    let state = if task["quiet"] == true {
        "quiet".to_owned()
    } else {
        display_value(&task["state"])
    };
    format!(
        "{} · {} · {state}",
        display_value(&task["key"]),
        display_value(&task["title"])
    )
}

fn push_plan_lines(
    label: &'static str,
    items: &Value,
    fields: &mut Vec<Field>,
    line: impl Fn(&Value) -> String,
) {
    let lines: Vec<_> = items.as_array().into_iter().flatten().map(line).collect();
    if !lines.is_empty() {
        fields.push(Field::Multiline(label, lines.join("\n  ")));
    }
}

fn push_reason_fields(body: &Value, fields: &mut Vec<Field>) {
    if body["state"] == "waiting" {
        return;
    }
    if body["failure"].is_object() {
        let failure = &body["failure"];
        let reason = display_field(failure, "reason");
        let source = display_field(failure, "source");
        fields.push(Field::SingleLine("Reason", format!("{reason} ({source})")));
        for (label, key) in [("Tried", "tried"), ("Needs", "needs"), ("Next", "next")] {
            if let Some(value) = failure[key].as_str() {
                fields.push(Field::Multiline(label, value.replace('\n', "\n  ")));
            }
        }
        return;
    }
    fields.push(Field::SingleLine(
        "Reason",
        display_field(body, "state_reason"),
    ));
    if body["cancel_reason"].is_object() {
        let cancel = &body["cancel_reason"];
        fields.push(Field::SingleLine(
            "Cancel words",
            display_field(cancel, "words"),
        ));
        if let Some(linked) = cancel["of"]["key"].as_str() {
            fields.push(Field::SingleLine("Duplicate of", linked.to_owned()));
        }
        if let Some(side_effects) = body["side_effects"].as_str() {
            fields.push(Field::Multiline(
                "Side effects",
                side_effects.replace('\n', "\n  "),
            ));
        }
    }
}

const NONE_STATED: &str = "None stated.";

fn push_result_fields(body: &Value, fields: &mut Vec<Field>) {
    push_result_sections(&body["result"], body["agent_name"].as_str(), fields);
    if body["result_version"]
        .as_i64()
        .is_some_and(|version| version > 0)
    {
        fields.push(Field::SingleLine(
            "Result version",
            task_field(body, "result_version"),
        ));
    }
    push_review_fields(body, fields);
}

fn push_result_sections(result: &Value, agent_name: Option<&str>, fields: &mut Vec<Field>) {
    fields.push(Field::SingleLine(
        "Headline",
        result["headline"]
            .as_str()
            .unwrap_or(NONE_STATED)
            .to_owned(),
    ));
    fields.push(Field::Multiline(
        "Deliverables",
        format_deliverables(&result["deliverables"]),
    ));
    fields.push(Field::Multiline(
        "Decisions",
        format_decisions(&result["decisions"]),
    ));
    fields.push(Field::Multiline("Verified", format_verified(result)));
    fields.push(Field::Multiline("Open", format_open(&result["open"])));
    fields.push(Field::Multiline(
        "Next",
        result["next"]
            .as_str()
            .map_or_else(|| NONE_STATED.to_owned(), multiline_indent),
    ));
    fields.push(Field::Multiline(
        "Confidence",
        format_confidence(&result["confidence"], agent_name),
    ));
}

fn push_review_fields(body: &Value, fields: &mut Vec<Field>) {
    if let Some(words) = body["review_words"].as_str() {
        fields.push(Field::SingleLine("Review", words.to_owned()));
    }
    if let Some(reason) = body["review_reason"].as_str() {
        fields.push(Field::SingleLine("Review reason", reason.to_owned()));
    }
    if let Some(revision) = body["review_revision"].as_i64() {
        fields.push(Field::SingleLine("Review revision", revision.to_string()));
    }
    if body["review_request"].is_object() {
        fields.push(Field::SingleLine(
            "Review request",
            format_waiting_request(&body["review_request"]),
        ));
    }
    if let Some(verdicts) = verdict_lines(&body["verdicts"]) {
        fields.push(verdicts);
    }
}

fn verdict_lines(verdicts: &Value) -> Option<Field> {
    let verdicts = verdicts.as_array().filter(|list| !list.is_empty())?;
    let lines = verdicts
        .iter()
        .map(|verdict| {
            format!(
                "{} ({}, {})",
                display_field(verdict, "words"),
                display_field(verdict, "channel"),
                display_time(&verdict["at"])
            )
        })
        .collect::<Vec<_>>()
        .join("\n  ");
    Some(Field::Multiline("Verdicts", format!("\n  {lines}")))
}

pub(super) fn multiline_indent(text: &str) -> String {
    text.replace('\n', "\n  ")
}

fn join_section_lines(lines: Vec<String>) -> String {
    if lines.is_empty() {
        NONE_STATED.to_owned()
    } else {
        lines
            .into_iter()
            .map(|line| multiline_indent(&line))
            .collect::<Vec<_>>()
            .join("\n  ")
    }
}

fn format_deliverables(value: &Value) -> String {
    let lines = value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let key = display_value(&item["key"]);
            if let Some(tombstone) = item["tombstone"].as_str() {
                if let Some(name) = item["name"].as_str() {
                    return format!("{key} {name} — {tombstone}");
                }
                return format!("{key} — {tombstone}");
            }
            let title = display_value(&item["title"]);
            if let Some(address) = item["link"]["address"].as_str() {
                let mut line = format!("{key} {title} (link: {address})");
                if let Some(reports) = format_link_reports(&item["link"]["reports"]) {
                    line.push_str(&format!(" — {reports}"));
                }
                line
            } else {
                let role = display_value(&item["role"]);
                let size = display_value(&item["size"]);
                format!("{key} {title} ({role}; {size} bytes)")
            }
        })
        .collect();
    join_section_lines(lines)
}

fn format_decisions(value: &Value) -> String {
    let lines = value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let mut line = display_value(&item["choice"]);
            if let Some(reason) = item["reason"].as_str() {
                line.push_str(&format!(" — {reason}"));
            }
            if let Some(alt) = item["alternatives_ruled_out"].as_str() {
                line.push_str(&format!("; alternatives ruled out: {alt}"));
            }
            if let Some(dead) = item["dead_ends"].as_str() {
                line.push_str(&format!("; dead ends: {dead}"));
            }
            append_checkpoint(&mut line, item);
            line
        })
        .collect();
    join_section_lines(lines)
}

fn format_verified(result: &Value) -> String {
    let mut lines: Vec<String> = result["verified"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let mut line = format!(
                "{} {} ({})",
                display_value(&item["key"]),
                display_value(&item["what"]),
                display_value(&item["state_line"])
            );
            if let Some(tombstone) = item["evidence_tombstone"]["tombstone"].as_str() {
                let key = item["evidence_file_key"]
                    .as_str()
                    .or_else(|| item["evidence_tombstone"]["key"].as_str())
                    .unwrap_or_default();
                if key.is_empty() {
                    line.push_str(&format!(" — {tombstone}"));
                } else {
                    line.push_str(&format!(" — {key} — {tombstone}"));
                }
            } else if let Some(evidence) = item["evidence"].as_str() {
                line.push_str(&format!(" — {evidence}"));
            }
            append_checkpoint(&mut line, item);
            line
        })
        .collect();
    if !lines.is_empty()
        && let Some(count) = result["verified_count"].as_str()
    {
        lines.insert(0, count.to_owned());
    }
    join_section_lines(lines)
}

fn format_open(value: &Value) -> String {
    let lines = value
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            let mut line = display_value(&item["text"]);
            if let Some(if_happens) = item["if_happens"].as_str() {
                line.truncate(line.trim_end().len());
                let end = line.trim_end_matches(['"', '\'', '”', '’', ')', ']']);
                if !end.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
                    line.push('.');
                }
                line.push_str(&format!(" If that happens: {if_happens}"));
            }
            append_checkpoint(&mut line, item);
            line
        })
        .collect();
    join_section_lines(lines)
}

fn format_confidence(value: &Value, agent_name: Option<&str>) -> String {
    if !value.is_object() {
        return NONE_STATED.to_owned();
    }
    let level = display_value(&value["level"]);
    let reason = multiline_indent(&display_value(&value["reason"]));
    match agent_name {
        Some(agent) => format!("{agent}: {level} — {reason}"),
        None => format!("{level} — {reason}"),
    }
}

fn append_checkpoint(line: &mut String, item: &Value) {
    if let Some(checkpoint) = item["checkpoint"].as_str() {
        line.push_str(&format!(" [checkpoint: {checkpoint}]"));
    }
}

fn task_file_name_and_size(file: &Value) -> (String, String) {
    let link = &file["link"];
    if link.is_object() {
        let mut name = link["title"]
            .as_str()
            .or_else(|| link["address"].as_str())
            .unwrap_or_default()
            .to_owned();
        if let Some(reports) = format_link_reports(&link["reports"]) {
            name = format!("{name} ({reports})");
        }
        (name, "link".to_owned())
    } else {
        (
            display_value(&file["file_name"]),
            format!("{} bytes", display_value(&file["size"])),
        )
    }
}

fn task_files(files: &Value) -> String {
    let files = files.as_array().map(Vec::as_slice).unwrap_or_default();
    let author_column = if files.iter().any(|file| file["added_by"].is_object()) {
        "Author"
    } else {
        "Agent name"
    };
    let rows: Vec<_> = files
        .iter()
        .map(|file| {
            let (name, size) = task_file_name_and_size(file);
            vec![
                display_value(&file["key"]),
                name,
                size,
                display_value(&file["summary"]),
                file["added_by"]["name"].as_str().map_or_else(
                    || display_value(&file["agent_name"]),
                    |name| format!("Added by {name}"),
                ),
                display_time(&file["created_at"]),
                display_time(&file["completed_at"]),
                display_value(&file["short_link"]),
            ]
        })
        .collect();
    if rows.is_empty() {
        return String::new();
    }
    let table = Table::builder()
        .columns(vec![
            "Key",
            "Name",
            "Size",
            "Summary",
            author_column,
            "Created at",
            "Completed at",
            "Short link",
        ])
        .rows(rows)
        .build()
        .human();
    format!("\n  {}", table.replace('\n', "\n  "))
}

fn task_waiting_requests(requests: &Value) -> String {
    requests
        .as_array()
        .into_iter()
        .flatten()
        .map(format_waiting_request)
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_waiting_request(request: &Value) -> String {
    if let Some(say) = output::notice_say(request) {
        return say.to_owned();
    }
    let base = format!(
        "{} ({})",
        display_field(request, "key"),
        display_field(&request["waits_on"], "name")
    );
    if request["blocking"] == false {
        format!("{base} · not blocking")
    } else {
        base
    }
}

async fn finish(store: &Store, options: TaskFinishOptions) -> Result<Outcome> {
    let (space, task) = task_named(store, options.space.as_deref(), &options.task).await?;
    let (mut request, digest) = match options.body_file {
        Some(path) => content::read_json_object(&path, "Give the finish body as a JSON object.")?,
        None => (serde_json::Map::new(), None),
    };
    request.insert("state".into(), json!(options.state));
    if let Some(reason) = options.reason {
        request.insert("reason".into(), json!(reason));
    }
    if let Some(headline) = options.headline {
        let result = request.entry("result").or_insert_with(|| json!({}));
        let result = result
            .as_object_mut()
            .ok_or_else(|| Failure::local(CLI_USAGE, "Give result as a JSON object."))?;
        result.insert("headline".into(), json!(headline));
    }
    if let Some(spend) = super::spend::report(options.spend) {
        request.insert("spend".into(), spend);
    }
    let path = space.path(&["tasks", &task, "finish"])?;
    let body = super::spend::send(
        &space.session,
        (Method::POST, &path),
        Value::Object(request),
        digest.as_deref(),
    )
    .await?;
    let state = display_value(&body["state"]);
    Ok(Outcome::new(
        body,
        Fields::builder()
            .values(vec![Field::SingleLine("State", state)])
            .build(),
    ))
}

async fn suggest(store: &Store, options: TaskSuggestOptions) -> Result<Outcome> {
    let TaskSuggestOptions {
        space,
        task,
        on,
        words,
    } = options;
    let words = read_suggestion_words(words)?;
    let anchors = parse_suggestion_anchors(on)?;
    let (space, task) = task_named(store, space.as_deref(), &task).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&[TASKS, &task, "suggestions"])?,
            Some(&json!({"words":words,"on":anchors})),
        )
        .await?;
    let line = suggestion_line(&body);
    Ok(Outcome::new(
        body,
        Fields::builder()
            .values(vec![Field::Multiline("Suggestion", line)])
            .build(),
    ))
}

pub(super) fn read_suggestion_words(words: Option<String>) -> Result<String> {
    match words {
        Some(words) => Ok(words),
        None if stdin().is_terminal() => Err(Failure::local(
            CLI_USAGE,
            "Pass --words or pipe the suggestion on standard input.",
        )),
        None => content::read_source(Path::new("-")),
    }
}

pub(super) fn parse_suggestion_anchors(on: Vec<String>) -> Result<Vec<Value>> {
    on.into_iter()
        .map(|anchor| {
            if let Some((record, revision)) = anchor.rsplit_once('@') {
                let revision = revision
                    .parse::<i64>()
                    .ok()
                    .filter(|revision| *revision > 0)
                    .ok_or_else(|| {
                        Failure::local(CLI_USAGE, "An anchor revision must be a positive number.")
                    })?;
                Ok(json!({"record":record,"revision":revision}))
            } else {
                Ok(json!({"record":anchor}))
            }
        })
        .collect()
}

pub(super) async fn withdraw_suggestion(
    store: &Store,
    space: Option<&str>,
    suggestion: &str,
) -> Result<Outcome> {
    run_suggestion_action(store, space, suggestion, "withdraw", None).await
}

pub(super) async fn address_suggestion(
    store: &Store,
    space: Option<&str>,
    suggestion: &str,
    by: &str,
) -> Result<Outcome> {
    run_suggestion_action(store, space, suggestion, "address", Some(&json!({"by":by}))).await
}

pub(super) async fn decline_suggestion(
    store: &Store,
    space: Option<&str>,
    suggestion: &str,
    reason: &str,
) -> Result<Outcome> {
    run_suggestion_action(
        store,
        space,
        suggestion,
        "decline",
        Some(&json!({"reason":reason})),
    )
    .await
}

pub(super) async fn run_suggestion_action(
    store: &Store,
    space: Option<&str>,
    suggestion: &str,
    action: &str,
    payload: Option<&Value>,
) -> Result<Outcome> {
    let (space, suggestion) = suggestion_named(store, space, suggestion).await?;
    let body = Http::for_session(&space.session)?
        .authorized(
            &space.session,
            Method::POST,
            &space.path(&["suggestions", &suggestion, action])?,
            payload,
        )
        .await?;
    let line = suggestion_line(&body);
    Ok(Outcome::new(
        body,
        Fields::builder()
            .values(vec![Field::Multiline("Suggestion", line)])
            .build(),
    ))
}

pub(super) fn suggestion_detail(suggestion: &Value) -> String {
    if let Some(say) = suggestion["say"].as_str() {
        return say.to_owned();
    }
    let mut lines = vec![
        suggestion_heading(suggestion),
        display_field(suggestion, "words"),
    ];
    for anchor in suggestion["on"].as_array().into_iter().flatten() {
        let key = anchor["key"]
            .as_str()
            .or_else(|| anchor["record"].as_str())
            .unwrap_or_default();
        lines.push(format!(
            "On {key}@{}: {}",
            display_value(&anchor["revision"]),
            display_field(anchor, "words")
        ));
    }
    for receipt in suggestion["receipts"].as_array().into_iter().flatten() {
        let mut line = format!(
            "{} {}{}",
            display_field(receipt, "kind"),
            display_time(&receipt["at"]),
            suggestion_receipt_detail(Some(receipt))
        );
        if let Some(words) = receipt["line"].as_str() {
            line.push_str(&format!(" · restated: {words}"));
        }
        lines.push(line);
    }
    lines.join("\n")
}

pub(super) fn suggestion_line(suggestion: &Value) -> String {
    if let Some(say) = suggestion["say"].as_str() {
        return say.to_owned();
    }
    let receipt = suggestion["receipts"]
        .as_array()
        .and_then(|receipts| receipts.last());
    let kind = receipt
        .and_then(|receipt| receipt["kind"].as_str())
        .unwrap_or("sent");
    let at = receipt.map_or_else(String::new, |receipt| display_time(&receipt["at"]));
    let detail = suggestion_receipt_detail(receipt);
    let waiting = suggestion["waiting"]
        .as_str()
        .map_or_else(String::new, |words| format!(" · {words}"));
    let read_back = suggestion["receipts"]
        .as_array()
        .and_then(|receipts| {
            receipts
                .iter()
                .find(|receipt| receipt["kind"] == "read_back")
                .and_then(|receipt| receipt["line"].as_str())
        })
        .map_or_else(String::new, |line| format!("\nrestated: {line}"));
    format!(
        "{} · {kind} {at}{detail}{waiting}\n{}{read_back}",
        suggestion_heading(suggestion),
        display_field(suggestion, "words")
    )
}

fn suggestion_heading(suggestion: &Value) -> String {
    let relay = suggestion["relayed_by"]["name"]
        .as_str()
        .map_or_else(String::new, |name| format!(" (relayed by {name})"));
    let corrects = suggestion["corrects"]
        .as_str()
        .map_or_else(String::new, |key| format!(" · corrects {key}"));
    format!(
        "{} · {}{relay}{corrects}",
        display_field(suggestion, "key"),
        display_field(&suggestion["author"], "name")
    )
}

fn suggestion_receipt_detail(receipt: Option<&Value>) -> String {
    let detail = receipt
        .and_then(|receipt| {
            receipt["by"]["label"]
                .as_str()
                .or_else(|| receipt["reason"].as_str())
        })
        .map_or_else(String::new, |words| format!(" ({words})"));
    let note = receipt
        .and_then(|receipt| receipt["note"].as_str())
        .map_or_else(String::new, |note| format!(" · {note}"));
    format!("{detail}{note}")
}
